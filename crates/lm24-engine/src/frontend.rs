//! Frontend: the menus and their transitions. The state machine of the 50 screens, the flow of the
//! game (Arcade, Championship, options, saves) and the race gate.
//!
//! | Piece | What it is |
//! |---|---|
//! | [`SCREENS`] | the 50 screens: number, name, update/drawing functions, background and texts |
//! | [`Menus`] | the state machine: the current screen (`DAT_101f9930`) and its state |
//! | [`Game`] | the fields shared with the race (session type, track, weather…) |
//! | [`Championship`] | the career: teams, e-mails, calendar and results |
//!
//! It is pure Rust: it receives requests ([`Request`]) and the host draws and plays sounds.
//! Addresses are from `frontend.dll` unless stated otherwise. The multiplayer screens are listed
//! but not implemented.

use std::path::Path;

use lm24_core::game_dir;
use lm24_data::frontend_flows::{self, championship as championship_data};
use lm24_data::sav::{SavFile, Standing};

use crate::input::{Binding, Mapping};
use crate::video::{ConfigVideo, Resolution, COMMON_RESOLUTIONS};

mod cup_cycle;
mod demo;
pub use demo::Demo;
pub use cup_cycle::{
    cup_weather_icon, CupCycle, CupRace, CupData, CUP_CENTER,
    GRID_RACES, RACES_PER_CUP, NEW_CAR_MS, TIME_ATTACK_TRACK,
};

//
// 1. The screen numbers (0..49): `DAT_101f9930`
//

/// How many screens the frontend has (the two pointer tables have 50 entries).
pub const SCREEN_NUMBER: usize = 50;

/// Screen 0: main menu.
pub const MAIN_MENU: u8 = 0;
/// Screen 1: Video Options.
pub const VIDEO_OPTIONS: u8 = 1;
/// Screen 2: Sound Options.
pub const SOUND_OPTIONS: u8 = 2;
/// Screen 3: Controller Options.
pub const CONTROLLER_OPTIONS: u8 = 3;
/// Screen 4: Car Setup (the Challenge/Time Attack variant).
pub const CAR_SETUP: u8 = 4;
/// Screen 5: Define Keys.
pub const SET_KEYS: u8 = 5;
/// Screen 6: the 3-item menu (attract/demo).
pub const MENU_ATRATIVO: u8 = 6;
/// Screen 7: Car Setup (the variant with *Select Car*).
pub const CAR_SETUP_7: u8 = 7;
/// Screen 8: Video Detail Options.
pub const VIDEO_DETAIL: u8 = 8;
/// Screen 9: the e-mail list.
pub const EMAIL_LIST: u8 = 9;
/// Screen 10: Time Attack / Challenge.
pub const TIME_ATTACK_CHALLENGE: u8 = 10;
/// Screen 11: Select Car + Car Setup (two pages of the same screen).
pub const SELECT_CAR: u8 = 11;
/// Screen 12: the open e-mail (the options depend on its class).
pub const EMAIL: u8 = 12;
/// Screen 13: New Season / Championship.
pub const CHAMPIONSHIP_SEASON: u8 = 13;
/// Screen 14: View Car (championship).
pub const VIEW_CAR: u8 = 14;
/// Screen 15: Championship Standings.
pub const STANDINGS: u8 = 15;
/// Screen 16: Le Mans Track.
pub const LE_MANS_TRACK: u8 = 16;
/// Screen 17: Car Setup (the championship variant).
pub const CAR_SETUP_17: u8 = 17;
/// Screen 18: Select Track (the race starts from here).
pub const SELECT_TRACK: u8 = 18;
/// Screen 20: Load / Save Game.
pub const SAVE_GAME_LIST: u8 = 20;
/// Screen 21: *Driver History*, the progress page (the second page of 45).
pub const DRIVER_HISTORY_PROGRESS: u8 = 21;
/// Screen 22: Replays.
pub const REPLAYS: u8 = 22;
/// Screen 25: Challenge Track.
pub const CHALLENGE_TRACK: u8 = 25;
/// Screen 27: Car Setup (*Adjust*, the expanded form).
pub const CAR_SETUP_ADJUSTMENT: u8 = 27;
/// Screen 28: Select Mode (Le Mans Pro/Amateur).
pub const SELECT_MODE: u8 = 28;
/// Screen 29: Challenge/Time Attack winner (trophy).
pub const CHALLENGE_TROPHY: u8 = 29;
/// Screen 30: Season Results.
pub const SEASON_RESULTS: u8 = 30;
/// Screen 31: Le Mans Results.
pub const LE_MANS_RESULTS: u8 = 31;
/// Screen 33: Telemetry.
pub const TELEMETRY: u8 = 33;
/// Screen 34: Sprint/Endurance champion (trophy).
pub const SPRINT_TROPHY: u8 = 34;
/// Screen 35: Le Mans champion (trophy).
pub const TROPHY_LE_MANS: u8 = 35;
/// Screen 36: *Player Name* + language, the first run screen.
pub const PLAYER_NAME: u8 = 36;
/// Screen 37: Calibration (wheel).
pub const CALIBRATION: u8 = 37;
/// Screen 38: Lap Records (modes).
pub const LAP_RECORDS: u8 = 38;
/// Screen 39: *Fastest Lap Records* (the list of the 14 tracks).
pub const FASTEST_LAP_RECORDS: u8 = 39;
/// Screen 40: Next Race (championship).
pub const NEXT_RACE: u8 = 40;
/// Screen 41: Arcade.
pub const ARCADE: u8 = 41;
/// Screen 42: Championship.
pub const CHAMPIONSHIP: u8 = 42;
/// Screen 44: Options.
pub const OPTIONS: u8 = 44;
/// Screen 45: Driver History (and the cheat codes).
pub const DRIVER_HISTORY: u8 = 45;
/// Screen 46: Load / Save Game (the name).
pub const SAVE_GAME_NAME: u8 = 46;

/// The multiplayer screens (23/43/47/48/49) are out of scope; they stay in the table so the 50
/// numbers add up.
pub const MULTIPLAYER_SCREENS: &[u8] = &[23, 43, 47, 48, 49];

//
// 2. The data of each screen (the table)
//

/// How much of the screen is confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    /// The items and destinations were read in the code.
    Detailed,
    /// Identified by the strings its drawing references.
    Identified,
    /// Only listed.
    Listed,
}

/// Whether the screen is single-player or multiplayer (out of scope).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// A single-player screen.
    Game,
    /// A network screen (`DirectPlay`), out of scope.
    Multiplayer,
}

/// What happens when an item is confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Goes to another screen.
    Screen(u8),
    /// Goes back to the previous screen (`DAT_101e29a0`).
    ReturnToPrevious,
    /// Opens the race gate (`+0x1c = 3`) from screen 18.
    OpenRace,
    /// Opens the race gate from the championship (screen 40): the type comes from the region (3
    /// *Sprint* / 4 *Endurance*) and the track from the calendar.
    OpenChampionshipRace,
    /// Select Mode (screen 28, `FUN_1003ee80`): 0 = *Amateur*, 1 = *Professional* (`+0x20e5c`).
    /// From the menu → screen 9; from 42/12 → screen 12 with 28 as the previous one.
    ModeLeMans(u8),
    /// Load Amateur/Pro Le Mans (screen 28, `FUN_1003eb20`): resumes the player's `.lma` (0) or
    /// `.lmp` (1) snapshot and opens the gate at once.
    LoadLeMans(u8),
    /// Asks for confirmation to quit (`DAT_101e2e14 = 1`).
    ConfirmOutput,
    /// Signs the team of the open e-mail (`ApplyTeamSigning`, `0x1004f2f0`).
    SignTeam,
    /// Chooses e-mail `i` of the list (the list is dynamic).
    ChooseEmail(usize),
    /// New season in the region (`0` *Sprint*, `1` *Endurance*): [`Championship::new_season`] and
    /// the inbox.
    NewSeason(u8),
    /// *Continue* of the region (`0` *Sprint*, `1` *Endurance*): makes that career the active one
    /// (`DAT_1021f200`) and goes to screen 13.
    ContinueSeason(u8),
    /// Goes to `screen` and sets the previous one to `previous` (*Back* of screen 37,
    /// `FUN_1002e4d0`).
    ScreenWithPrevious { screen: u8, previous: u8 },
    /// *Calibrate Controller* (screen 3): goes to screen 37 only with an analog controller (`+0x90
    /// != 0`; `FUN_1002f250`).
    Calibrate,
    /// Improvement: with a pad or wheel next to the keyboard, screen 3 has *Define Keys* (the
    /// keyboard map), *Define Controller* (the pad map) and *Define Wheel*; all open screen 5 for
    /// that device.
    SetMap(MapDevice),
    /// Opens screen 20 in a mode (`DAT_101eca60`), with 46 as the previous one (`FUN_10045e80`,
    /// cases 0/1/2).
    OpenSave(SaveMode),
    /// Opens screen 20 in a mode with another previous screen (*Save Game* of 13, `FUN_100511a0`
    /// case 3).
    OpenSaveWith { mode: SaveMode, previous: u8 },
    /// *Back* of screen 40 (`FUN_10051a30` case 3): goes to the previous one, or to 42 if that was
    /// *Car Setup* 27.
    ReturnFromNextRace,
    /// *Race* of screen 16 (*Le Mans Track*, `FUN_100537f0` case 1): the 24 Hours gate (type 5,
    /// track 7, `+0x20e44` = the chosen duration).
    OpenRaceLeMans,
    /// An item of 41 (`FUN_100344f0`): *Challenge* (`false`) or *Time Attack* (`true`); sets the
    /// mode ([`Game::time_attack`]) and goes to 10 (see [`cup_cycle`]).
    Cup { time_attack: bool },
    /// A cup item of 10 (`FUN_10034b00`): `0..3` = GT2/Prototype/GT1 (with the Amateur/Pro level of
    /// the list), `3..6` = the reverse cups. Enter → screen 4.
    ChooseCup(u8),
    /// *Race* of 24 (`FUN_10037d50` case 0): Time Attack → 26, Challenge → 25.
    CupRace,
    /// *Race* of 25 / *Select* of 26: the cup gate `FUN_1001f570`.
    OpenCupRace,
    /// Destination not identified (only the text is known).
    WithoutAction,
    /// *New Game* of screen 46 (`FUN_10045e80` case 3): opens *Overwrite Unsaved Data?*.
    NewGame,
    /// *Change Driver Name* of screen 45 (`FUN_100405e0` case 0): opens the name (`DAT_101e2d64 =
    /// 1`).
    ChangeName,
    /// An item of screen 39 (`FUN_100475b0`): chooses track `DAT_101ece40` and opens screen 38.
    LapRecords(u8),
}

/// The label of an item: fixed (from the table) or dynamic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    /// The text of the item (as in the table).
    Fixed(&'static str),
    /// The subject of e-mail `i` (the line, not the selected one) of screen 9.
    EmailSubject(usize),
    /// A line of screens 3/37 whose text depends on the controller (see [`ControlLine`]).
    Control(ControlLine),
    /// A line of screen 2 whose text depends on the sound device (see [`SoundLine`]).
    Sound(SoundLine),
    /// A line of screen 8 (*Video Detail Options*): option `i` of [`VIDEO_DETAIL_LABEL`] and the
    /// chosen value, in a single string (`"Bilinear On"`…).
    Detail(usize),
    /// A line of screen 5 (*Define Keys*): action `i` (0..14, in the order of `Mapping::bindings`)
    /// and its key, `"<Name> - <key>"` (type 2 of `FUN_1000ce40`).
    Key(usize),
    /// Item 0 of screen 1: the name of the chosen adapter (`FUN_100307e0`).
    Adapter,
    /// Item 1 of screen 1: the chosen mode as `"%dx%dx%d"` (width × height × bits). The bits are
    /// [`MODE_BITS`].
    Mode,
    /// Improvement: item 2 of screen 1, `"Display Mode - <mode>"` ([`DisplayMode`]). The original
    /// has no such line (it always runs in DirectDraw full screen).
    DisplayMode,
    /// An item of screen 20: the name of saved game `i` ([`Menus::saved_games`]).
    SavedGame(usize),
    /// Line 2 of screen 18: `"Time - <hour>"` (`"%s - %s"`, `0x10084f74`).
    SelectTrackHour,
    /// Line 3 of screen 18: `Pits Off` / `Amateur` / `Professional`.
    SelectTrackPits,
    /// The *Load* items of screen 28 (`FUN_1003f130`): `"Load Amateur Le Mans"` (0) or `"Load Pro
    /// Le Mans"` (1), with `" - <player>"`.
    LoadLeMans(u8),
    /// An item of screen 22: the name of replay `i` ([`Menus::list_replays`]; without extension).
    Replay(usize),
    /// A cup item of screen 10 (`0..3` GT2/Prototype/GT1 + level; `3..6` reverse cups).
    Cup(u8),
}

/// The 7 dynamic lines of screen 2 (*Sound Options*; constructor `FUN_1002d8d0`). The 8th is
/// *Back*, a fixed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundLine {
    /// Line 0: the device name (`+0x1f6e0 + i×300`), or *No Sound Available*.
    Device,
    /// Line 1: *3D Sound On*/*Off*, or *3D Sound Unavailable*.
    Som3d,
    /// Line 2: the *Sound Vol* bar (`+0x20c5c`).
    SoundVolume,
    /// Line 3: the *Music Vol* bar (`+0x20c64`).
    MusicVolume,
    /// Line 4: the *Commentary Vol* bar (`+0x20c60`).
    CommentaryVolume,
    /// Line 5: *Channels - 8/16/32/64* (`+0x20c68`).
    Channels,
    /// Line 6: the speaker mode (`+0x1f778 + i×300`, 1..5).
    Speakers,
    /// Line 7 (improvement): where the race music comes from, [`MusicOrigin`].
    MusicOrigin,
    /// Line 8 (improvement), only with *Audio CD*: the CD drive, *Automatic* or one of the drives
    /// with audio tracks.
    CdReader,
    /// The last line before *Back* (improvement): *Pause Music - On/Off*, whether the pause menu
    /// pauses the music.
    MusicPause,
}

/// The lines of screens 3 (*Controller Options*) and 37 (*Calibration*) whose text depends on the
/// state (constructors `FUN_1002f510` and `FUN_1002ec10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlLine {
    /// Improvement: the active device next to the keyboard (*Controller Type*): ←/→ choose keyboard
    /// only, the pad or the wheel.
    ActiveDevice,
    /// Screen 3, line 0: the name of the chosen controller (names at `+0x20218`, stride 200,
    /// without the mouse).
    Controller,
    /// Screen 3, line 2: `"Calibrate Controller"` (analog) or `"Calibrate Unavailable"`.
    Calibrate,
    /// Screen 3, line 3: `"Force Feedback Unavailable"` (no FF, `+0x98 == 0`) or `"Force Feedback
    /// Off"`/`"Force Feedback On"` (`+0xb4`).
    ForceFeedback,
    /// Screen 37, line 0: `"X Sensitivity"` (`+0xa4`).
    SensitivityX,
    /// Screen 37, line 1: `"Y Sensitivity"` (`+0xa8`).
    SensitivityY,
    /// Screen 37, line 2: `"X Dead Zone"` (`+0x9c`).
    DeadZoneX,
    /// Screen 37, line 3: `"Y Dead Zone"` (`+0xa0`).
    DeadZoneY,
}

/// Minimum of the sensitivities and dead zones on screen 37 (`0x28`, `FUN_1002e4d0`).
pub const MINIMUM_CALIBRATION: i32 = 0x28;
/// Direct sensitivity (1:1, divisor `0x1000`), the default: 50 on the screen.
pub const DIRECT_SENSITIVITY: i32 = 0x1000;
/// Maximum divisor of the sensitivity, the weakest response (0 on the screen). The original stops
/// at `0xfff`; the scale was extended (improvement).
pub const MAXIMUM_SENSITIVITY: i32 = 2 * DIRECT_SENSITIVITY - MINIMUM_CALIBRATION;
/// Maximum dead zone (`0xfd7`).
pub const DEAD_MAXIMUM_ZONE: i32 = 0xfd7;
/// Sensitivity step per press (`0x51`).
pub const STEP_SENSITIVITY: i32 = 0x51;
/// Dead zone step per press (`0x50`).
pub const DEAD_STEP_ZONE: i32 = 0x50;

/// The bar of a line of screen 37 as a number from 0 to 100 (improvement; the original only has the
/// bar).
pub fn n0_100_calibration(l: ControlLine, value: i32) -> Option<i32> {
    let (full, travel) = match l {
        ControlLine::SensitivityX | ControlLine::SensitivityY => {
            (MAXIMUM_SENSITIVITY - value, MAXIMUM_SENSITIVITY - MINIMUM_CALIBRATION)
        }
        ControlLine::DeadZoneX | ControlLine::DeadZoneY => {
            (value - MINIMUM_CALIBRATION, DEAD_MAXIMUM_ZONE - MINIMUM_CALIBRATION)
        }
        _ => return None,
    };
    Some((full.clamp(0, travel) * 100 + travel / 2) / travel)
}

/// Shortcut for a dynamic line of screens 3/37.
const fn line(l: ControlLine, action: Action) -> Item {
    Item {
        label: Label::Control(l),
        action,
    }
}

/// Shortcut for a dynamic line of screen 2.
const fn sound_line(l: SoundLine) -> Item {
    Item {
        label: Label::Sound(l),
        action: Action::WithoutAction,
    }
}

/// A navigable item of a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    /// The label.
    pub label: Label,
    /// What confirming it does.
    pub action: Action,
}

/// Shortcut for an item with fixed text.
const fn item(label: &'static str, action: Action) -> Item {
    Item {
        label: Label::Fixed(label),
        action,
    }
}

/// The description of one of the 50 screens.
#[derive(Debug, Clone, Copy)]
pub struct DescribedScreen {
    /// The number (0..49): the position in the pointer table.
    pub number: u8,
    /// A descriptive name, not the title drawn on the screen.
    pub name: &'static str,
    /// Address of the update/input function (`0x10093150 + screen*4`).
    pub update: u32,
    /// Address of the drawing function (`0x10093fd0 + screen*4`).
    pub drawing: u32,
    /// The background in the `.pck` (name of the `.f24`). `None` = the default one or drawn in
    /// another way.
    pub background: Option<&'static str>,
    /// The style/layout (`+0x288` of the block; blocks of `0x294` from `0x101f1160`) = the list
    /// font.
    pub style: u8,
    /// How many items are visible at once (`+0x28c`; the list scrolls).
    pub visible: usize,
    /// How much is confirmed.
    pub confirmation: Confirmation,
    /// The navigable items (with their destination). Empty when it is not known.
    pub items: &'static [Item],
    /// The text referenced by the drawing of the screen.
    pub texts: &'static [&'static str],
    /// Single-player or multiplayer.
    pub scope: Scope,
}

/// Builds a single-player screen.
#[allow(clippy::too_many_arguments)]
const fn screen(
    number: u8,
    name: &'static str,
    update: u32,
    drawing: u32,
    background: Option<&'static str>,
    style: u8,
    visible: usize,
    confirmation: Confirmation,
    items: &'static [Item],
    texts: &'static [&'static str],
) -> DescribedScreen {
    DescribedScreen {
        number,
        name,
        update,
        drawing,
        background,
        style,
        visible,
        confirmation,
        items,
        texts,
        scope: Scope::Game,
    }
}

/// Builds a multiplayer screen.
const fn screen_mj(number: u8, name: &'static str, update: u32, drawing: u32) -> DescribedScreen {
    DescribedScreen {
        number,
        name,
        update,
        drawing,
        background: None,
        style: 0,
        visible: 0,
        confirmation: Confirmation::Listed,
        items: &[],
        texts: &[],
        scope: Scope::Multiplayer,
    }
}

// --- the items ---

/// The 6 items of the main menu (`FUN_100488e0`; destinations in the `switch` of `FUN_10048290`).
pub const ITEMS_MAIN_MENU: &[Item] = &[
    item("Le Mans 24 Hours", Action::Screen(SELECT_MODE)),
    item("Arcade", Action::Screen(ARCADE)),
    item("Championship", Action::Screen(CHAMPIONSHIP)),
    item("Driver History", Action::Screen(DRIVER_HISTORY)),
    item("Options", Action::Screen(OPTIONS)),
    item("Quit Game", Action::ConfirmOutput),
];

/// The items of Options (screen 44, `FUN_10048bd0`): the original's 5 and *Select Language*
/// (improvement), which opens the flags screen.
pub const OPTIONS_ITEMS: &[Item] = &[
    item("Video Options", Action::Screen(VIDEO_OPTIONS)),
    item("Sound Options", Action::Screen(SOUND_OPTIONS)),
    item("Controller Options", Action::Screen(CONTROLLER_OPTIONS)),
    item("Video Detail Options", Action::Screen(VIDEO_DETAIL)),
    item("Select Language", Action::Screen(PLAYER_NAME)),
    item("Main Menu", Action::Screen(MAIN_MENU)),
];

/// The animation between the corners of screen 21.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ProgressAnimation {
    /// `DAT_101e2d2c`: 0 = stopped, 1 = →, 2 = ←, 3 = ↓, 4 = ↑.
    pub direction: u8,
    /// `DAT_101e2d30`: the angle, from 0 to π/2.
    pub angle: f32,
}

/// The animations of screen 18 (drawing `FUN_1003d1c0`; globals in brackets): the turn of the track
/// image, the fade of the name and the masks on entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackAnimation {
    /// The angle (`_DAT_101e2cb0`), 0..2π.
    pub angle: f32,
    /// 0 = stopped; −1 = ← (previous track); +1 = → (next).
    pub direction: i32,
    /// The swap was not done yet in this turn (`DAT_101ee1e0`).
    pub pending_swap: bool,
    /// Direction of the name strength (`DAT_101ee6c4`).
    pub name_sign: i32,
    /// Strength of the name (`DAT_101e2ca8`), 0..255.
    pub name_force: i32,
    /// Strength of the masks (`DAT_101e2ca4`); 0 = finished.
    pub mask: i32,
}

impl Default for TrackAnimation {
    /// The first frame of the screen (`FUN_1003d1c0`, sub-state 0).
    fn default() -> Self {
        TrackAnimation {
            angle: 0.0,
            direction: 0,
            pending_swap: false,
            name_sign: -1,
            name_force: 0xff,
            mask: 0xff,
        }
    }
}

impl TrackAnimation {
    /// The scales of the track image (`FUN_1000fae0`, parameters 4 and 5): width `c·(c+1)/2`
    /// (negative = mirrored) and height `(c+1)/2`, with `c = cos(angle)`.
    pub fn scales(&self) -> (f32, f32) {
        let c = self.angle.cos();
        ((c + 1.0) * c * 0.5, (c + 1.0) * 0.5)
    }
}

/// How much the angle of screen 21 grows per second (`0x1006fb7c`, 5.6548667 ≈ 1.8π).
pub const PROGRESS_SPEED: f32 = 5.654_866_7;

/// Origin of the progress image at each corner (table `0x10095cb0`).
pub const PROGRESS_CORNERS: [(i32, i32); 4] = [(0, 0), (-640, 0), (0, -480), (-640, -480)];

/// The 14 tracks of screen 39 (constructor `FUN_100478a0`: 14 names from `0x1024e360 + id×0x21` and
/// *Back*) and the track number of each line.
pub const RECORD_TRACKS: [u8; 14] = [2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 15, 16, 18, 19];

/// The 15 items of Fastest Lap Records (screen 39): 14 tracks (type 1, scale 0.5) and *Back* (→
/// 45). Esc is the generic one (the last item).
pub const FASTEST_ITEMS_LAP_RECORDS: &[Item] = &[
    item(TRACK_NAMES[2], Action::LapRecords(2)),
    item(TRACK_NAMES[3], Action::LapRecords(3)),
    item(TRACK_NAMES[4], Action::LapRecords(4)),
    item(TRACK_NAMES[5], Action::LapRecords(5)),
    item(TRACK_NAMES[6], Action::LapRecords(6)),
    item(TRACK_NAMES[7], Action::LapRecords(7)),
    item(TRACK_NAMES[8], Action::LapRecords(8)),
    item(TRACK_NAMES[9], Action::LapRecords(9)),
    item(TRACK_NAMES[12], Action::LapRecords(12)),
    item(TRACK_NAMES[13], Action::LapRecords(13)),
    item(TRACK_NAMES[15], Action::LapRecords(15)),
    item(TRACK_NAMES[16], Action::LapRecords(16)),
    item(TRACK_NAMES[18], Action::LapRecords(18)),
    item(TRACK_NAMES[19], Action::LapRecords(19)),
    item("Back", Action::Screen(DRIVER_HISTORY)),
];

/// The only item of Lap Records (screen 38; constructor `FUN_10044220`: style 2, 5 visible, the
/// text is *Back*).
pub const LAP_ITEMS_RECORDS: &[Item] = &[item("Back", Action::Screen(FASTEST_LAP_RECORDS))];

/// The only item of Telemetry (screen 33; constructor `FUN_1004a9f0`: style 2, 5 visible, type 1).
pub const TELEMETRY_ITEMS: &[Item] = &[item("Back", Action::WithoutAction)];

/// How many columns (modes) screen 38 has (`DAT_101ece44 = 2`): *Arcade/Amateur* (`DAT_101ece48 =
/// 0`) and *Professional* (1).
pub const RECORD_COLUMNS: i32 = 2;
/// How many rows (classes): 3 (*GT1*, *GT2*, *Prototype*; blocks `2k+mode` of the `.rec`).
pub const RECORD_LINES: i32 = 3;
/// How many times each block of the `.rec` has.
pub const TIMES_PER_BLOCK: usize = 6;
/// The fallback track when `trackNN.rec` does not open (`..\data\records\track07.rec`).
pub const RECORD_RESOURCE_TRACK: u8 = 7;
/// How much the animation angle of 38 grows per second: `6.2831855 / fps` per frame (`0x1006e09c` /
/// `0x10092e9c`); it ends at π/2.
pub const RECORD_SPEED: f32 = std::f32::consts::TAU;
/// The `double` values of the slide: 640 (x, `0x1006fb60`) and 480 (y, `0x1006fb40`).
pub const RECORD_PAGE_WIDTH: f64 = 640.0;
/// See [`RECORD_PAGE_WIDTH`].
pub const RECORD_PAGE_HEIGHT: f64 = 480.0;
/// The factor the drawing applies to the times of track 7 (1.9 at `0x1006fb80`, `0x10043b3d`).
pub const LE_MAN_TIME_FACTOR: f64 = 1.9;

/// The slide animation of screen 38 (`DAT_101ece24`/`DAT_101e2d50`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RecordAnimation {
    /// `DAT_101ece24`: 0 = stopped; 1 = ↓ (row+1), 2 = ↑, 3 = → (column+1), 4 = ←.
    pub direction: u8,
    /// `DAT_101e2d50`: the angle, from 0 to π/2.
    pub angle: f32,
}

/// A lap time as `DrawLapRecords` writes it (`0x10043b0a..0x10043c20`): `ticks × 100 / 30`
/// hundredths (times 1.9 on track 7), then minutes, seconds and hundredths.
pub fn record_time(ticks: u32, track: u8) -> String {
    let mut v = (i64::from(ticks) * 100 / 30) as i32;
    if track == 7 {
        v = (f64::from(v) * LE_MAN_TIME_FACTOR) as i32;
    }
    let d = |x: i32| char::from(b'0' + x.rem_euclid(10) as u8);
    let mut s = String::new();
    if v > 59999 {
        s.push(d(v / 60000));
    }
    s.push(d(v / 6000));
    s.push(':');
    s.push(char::from(b'0' + (v / 1000).rem_euclid(6) as u8));
    s.push(d(v / 100));
    s.push('.');
    s.push(d(v / 10));
    s.push(d(v));
    s
}

/// The 15 codes *Change Driver Name* compares (`__strcmpi`, `FUN_10040750`) before accepting the
/// name; a code does not change the name (`DAT_101e2e10 = 1`).
pub const NAME_CODES: [&str; 15] = [
    "Toyota1999",
    "1999Audi",
    "19BMW99",
    "Deboracing",
    "allthecarsnow",
    "alltracksplease",
    "lemansoffers",
    "endoffers",
    "prevoff",
    "1999cheatcars",
    "Deboralm",
    "makeitpeasy",
    "makeitnormal",
    "speedo2",
    "speedo3",
];

/// The 5 items of Driver History (screen 45; constructor `FUN_100418a0`; destinations in the
/// `switch` of `FUN_100405e0`). Items 1..3 set the previous screen to 45.
pub const DRIVER_ITEMS_HISTORY: &[Item] = &[
    item("Change Driver Name", Action::ChangeName),
    item(
        "View CV",
        Action::ScreenWithPrevious {
            screen: DRIVER_HISTORY_PROGRESS,
            previous: DRIVER_HISTORY,
        },
    ),
    item(
        "Fastest Lap Records",
        Action::ScreenWithPrevious {
            screen: 39,
            previous: DRIVER_HISTORY,
        },
    ),
    item(
        "Load/Save Game",
        Action::ScreenWithPrevious {
            screen: SAVE_GAME_NAME,
            previous: DRIVER_HISTORY,
        },
    ),
    item("Main Menu", Action::Screen(MAIN_MENU)),
];

/// The 5 items of screen 46 (*Load Save Game*; constructor `FUN_100463a0`, actions `FUN_10045e80`).
/// *New Game* asks *Overwrite Unsaved Data?*.
pub const SAVE_ITEMS_GAME_NAME: &[Item] = &[
    item("Load Game", Action::OpenSave(SaveMode::Load)),
    item("Save Game", Action::OpenSave(SaveMode::Save)),
    item("Delete Game", Action::OpenSave(SaveMode::Erase)),
    item("New Game", Action::NewGame),
    item(
        "Back",
        Action::ScreenWithPrevious {
            screen: DRIVER_HISTORY,
            previous: MAIN_MENU,
        },
    ),
];

/// The 4 items of Arcade (screen 41, `FUN_100344f0`).
pub const ARCADE_ITEMS: &[Item] = &[
    item("Challenge", Action::Cup { time_attack: false }),
    item("Time Attack", Action::Cup { time_attack: true }),
    item("Practice", Action::Screen(SELECT_CAR)),
    item("Main Menu", Action::Screen(MAIN_MENU)),
];

/// The items of Video Options (screen 1, constructor `FUN_10030960`, `0x101f1674 = 3`): two
/// widgets and *Back*. Improvement: the rewrite adds item 2, *Display Mode*
/// ([`Label::DisplayMode`]), and *Back* moves to 3.
pub const VIDEO_ITEMS_OPTIONS: &[Item] = &[
    Item {
        label: Label::Adapter,
        action: Action::WithoutAction,
    },
    Item {
        label: Label::Mode,
        action: Action::WithoutAction,
    },
    Item {
        label: Label::DisplayMode,
        action: Action::WithoutAction,
    },
    item("Back", Action::ReturnToPrevious),
];

const fn detail_line(i: usize) -> Item {
    Item {
        label: Label::Detail(i),
        action: Action::WithoutAction,
    }
}

/// The 9 items of screen 8 without *install* (`DAT_101e28f8 == 0`; constructor `FUN_1002fce0`,
/// `0x101f2880 = 9 + (install != 0)`): the 8 lists and *Back*.
pub const VIDEO_ITEMS_DETAIL: &[Item] = &[
    detail_line(0),
    detail_line(1),
    detail_line(2),
    detail_line(3),
    detail_line(4),
    detail_line(5),
    detail_line(6),
    detail_line(7),
    detail_line(HD_SKY),
    detail_line(V_SYNC),
    detail_line(FRAME_LIMIT),
    detail_line(INTERPOLATION),
    detail_line(MAX_DRAW_DISTANCE),
    item("Back", Action::ReturnToPrevious),
];

/// The 10 items of screen 8 with *install* (`DAT_101e28f8 != 0`): the 8 lists, *Force 2MB Textures*
/// Off/On (`DAT_1024f028`) at item 8 and *Back*.
pub const ITEMS_VIDEO_DETAIL_WITH_INSTALL: &[Item] = &[
    detail_line(0),
    detail_line(1),
    detail_line(2),
    detail_line(3),
    detail_line(4),
    detail_line(5),
    detail_line(6),
    detail_line(7),
    detail_line(8),
    detail_line(HD_SKY),
    detail_line(V_SYNC),
    detail_line(FRAME_LIMIT),
    detail_line(INTERPOLATION),
    detail_line(MAX_DRAW_DISTANCE),
    item("Back", Action::ReturnToPrevious),
];

/// The items of Sound Options (screen 2; constructor `FUN_1002d8d0`): device · 3D · 3 bars ·
/// Channels · speakers, plus the music lines (improvements) and *Back*.
pub const SOUND_ITEMS_OPTIONS: &[Item] = &[
    sound_line(SoundLine::Device),
    sound_line(SoundLine::Som3d),
    sound_line(SoundLine::SoundVolume),
    sound_line(SoundLine::MusicVolume),
    sound_line(SoundLine::CommentaryVolume),
    sound_line(SoundLine::Channels),
    sound_line(SoundLine::Speakers),
    sound_line(SoundLine::MusicOrigin),
    sound_line(SoundLine::MusicPause),
    item("Back", Action::ReturnToPrevious),
];

/// The items of screen 2 with *Music Source - Audio CD*: line 8 is *CD Drive*
/// ([`SoundLine::CdReader`], improvement).
pub const ITEMS_SOUND_OPTIONS_WITH_READER: &[Item] = &[
    sound_line(SoundLine::Device),
    sound_line(SoundLine::Som3d),
    sound_line(SoundLine::SoundVolume),
    sound_line(SoundLine::MusicVolume),
    sound_line(SoundLine::CommentaryVolume),
    sound_line(SoundLine::Channels),
    sound_line(SoundLine::Speakers),
    sound_line(SoundLine::MusicOrigin),
    sound_line(SoundLine::CdReader),
    sound_line(SoundLine::MusicPause),
    item("Back", Action::ReturnToPrevious),
];

/// The texts of line 6 (the speakers), in list order: choice `k` ↔ `+0x1f778 = k+1` (from
/// `0x10086880`).
pub const SPEAKERS: [&str; 5] = [
    "Headphones",
    "Mono",
    "Quadraphonic",
    "Stereo",
    "Surround Sound",
];

/// Step of the volume bars of screen 2: 0.01 per frame with the key held (`[0x1006fae4]`;
/// `0x1002d316`/`0x1002d361`).
pub const STEP_VOLUME: f32 = 0.01;

/// How many sound devices line 0 shows, at most (`min(+0x20c54, 0x10)`).
pub const DEVICE_MAXIMUM: usize = 16;

/// The controller brand, which decides the button symbols (improvement).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControllerFamily {
    /// × ○ □ △, L1, R2, *Options*…
    #[default]
    PlayStation,
    /// A B X Y, LB, RT, *Menu*…
    Xbox,
}

/// Whose map screen 5 edits (improvement: the original has one device at a time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapDevice {
    /// The keyboard (the original's screen).
    #[default]
    Keyboard,
    /// The pad.
    Controller,
    /// The wheel.
    SteeringWheel,
}

impl MapDevice {
    /// The device that drives when this one is chosen: itself, or the other if it is not connected.
    /// The keyboard is always the keyboard.
    pub fn or_on(self, controller: bool, steering_wheel: bool) -> MapDevice {
        use MapDevice::*;
        match self {
            Keyboard => Keyboard,
            SteeringWheel if steering_wheel => SteeringWheel,
            Controller if controller => Controller,
            _ if controller => Controller,
            _ if steering_wheel => SteeringWheel,
            _ => Keyboard,
        }
    }
}

/// The 5 items of Controller Options (screen 3; constructor `FUN_1002f510`, update `FUN_1002f250`).
pub const CONTROLLER_ITEMS_OPTIONS: &[Item] = &[
    line(ControlLine::Controller, Action::WithoutAction),
    item("Define Controller", Action::Screen(SET_KEYS)),
    line(ControlLine::Calibrate, Action::Calibrate),
    line(ControlLine::ForceFeedback, Action::WithoutAction),
    item("Back", Action::ReturnToPrevious),
];

/// Improvement: screen 3 with the pad active. Line 0 (the original's selector) chooses the active
/// device; *Define Keys* is the keyboard, *Define Controller* the pad.
pub const ITEMS_CONTROLLER_OPTIONS_WITH_CONTROLLER: &[Item] = &[
    line(ControlLine::ActiveDevice, Action::WithoutAction),
    item("Define Keys", Action::SetMap(MapDevice::Keyboard)),
    item("Define Controller", Action::SetMap(MapDevice::Controller)),
    line(ControlLine::Calibrate, Action::Calibrate),
    item("Back", Action::ReturnToPrevious),
];

/// Improvement: screen 3 driving only with the keyboard. It is digital, so calibration is
/// *Unavailable*, as in the original.
pub const ITEMS_CONTROLLER_OPTIONS_WITH_KEYBOARD: &[Item] = &[
    line(ControlLine::ActiveDevice, Action::WithoutAction),
    item("Define Keys", Action::SetMap(MapDevice::Keyboard)),
    line(ControlLine::Calibrate, Action::Calibrate),
    item("Back", Action::ReturnToPrevious),
];

/// Improvement: screen 3 with the wheel active: *Define Wheel* and the original's *Force Feedback*
/// line.
pub const ITEMS_CONTROLLER_OPTIONS_WITH_STEERING_WHEEL: &[Item] = &[
    line(ControlLine::ActiveDevice, Action::WithoutAction),
    item("Define Keys", Action::SetMap(MapDevice::Keyboard)),
    item("Define Wheel", Action::SetMap(MapDevice::SteeringWheel)),
    line(ControlLine::Calibrate, Action::Calibrate),
    line(ControlLine::ForceFeedback, Action::WithoutAction),
    item("Back", Action::ReturnToPrevious),
];

/// The 5 items of Calibration (screen 37; constructor `FUN_1002ec10`, update `FUN_1002e4d0`): four
/// bars and *Back*, which returns to screen 3 with 44 as the previous one.
pub const CALIBRATION_ITEMS: &[Item] = &[
    line(ControlLine::SensitivityX, Action::WithoutAction),
    line(ControlLine::SensitivityY, Action::WithoutAction),
    line(ControlLine::DeadZoneX, Action::WithoutAction),
    line(ControlLine::DeadZoneY, Action::WithoutAction),
    item(
        "Back",
        Action::ScreenWithPrevious {
            screen: CONTROLLER_OPTIONS,
            previous: OPTIONS,
        },
    ),
];

/// The (EN) names of the 15 actions of screen 5, in the order of the record (`+0x202c0..+0x202ce`)
/// and of `Mapping::bindings` (tables `0x10086e08`..`0x10086f10`).
pub const ACTION_NAMES: [&str; 15] = [
    "Accelerate",
    "Brake",
    "Left",
    "Right",
    "Gear Up",
    "Gear Down",
    "Lights",
    "Look Back",
    "Change View",
    "Rev Limiter Up",
    "Rev Down",
    "Camera Up",
    "Camera Down",
    "Camera In",
    "Camera Out",
];

/// Shortcut for the line of action `i` of screen 5.
const fn key_line(i: usize) -> Item {
    Item {
        label: Label::Key(i),
        action: Action::WithoutAction,
    }
}

/// Index of *Reset to Default* on screen 5 (`DAT_101f20c8 == 0xf`).
pub const RESET_LINE_KEYS: usize = 15;

/// The 17 items of Define Keys (screen 5; constructor `FUN_10033b70`, `0x101f20c4 = 0x11`): the 15
/// actions (type 2), *Reset to Default* and *Back*.
pub const ITEMS_SETS_KEYS: &[Item] = &[
    key_line(0),
    key_line(1),
    key_line(2),
    key_line(3),
    key_line(4),
    key_line(5),
    key_line(6),
    key_line(7),
    key_line(8),
    key_line(9),
    key_line(10),
    key_line(11),
    key_line(12),
    key_line(13),
    key_line(14),
    item("Reset to Default", Action::WithoutAction),
    item(
        "Back",
        Action::ScreenWithPrevious {
            screen: CONTROLLER_OPTIONS,
            previous: OPTIONS,
        },
    ),
];

/// The readable name of a DirectInput scancode (`DIK_*`), for screen 5. The original uses the
/// Windows layout (`FUN_10026740`: `MapVirtualKeyExA`); here it is a fixed table.
pub fn scancode_name(sc: u8) -> String {
    const LETTERS: [(u8, &str); 26] = [
        (0x1e, "A"),
        (0x30, "B"),
        (0x2e, "C"),
        (0x20, "D"),
        (0x12, "E"),
        (0x21, "F"),
        (0x22, "G"),
        (0x23, "H"),
        (0x17, "I"),
        (0x24, "J"),
        (0x25, "K"),
        (0x26, "L"),
        (0x32, "M"),
        (0x31, "N"),
        (0x18, "O"),
        (0x19, "P"),
        (0x10, "Q"),
        (0x13, "R"),
        (0x1f, "S"),
        (0x14, "T"),
        (0x16, "U"),
        (0x2f, "V"),
        (0x11, "W"),
        (0x2d, "X"),
        (0x15, "Y"),
        (0x2c, "Z"),
    ];
    if let Some((_, n)) = LETTERS.iter().find(|(c, _)| *c == sc) {
        return n.to_string();
    }
    let n = match sc {
        0x01 => "ESCAPE",
        0x02..=0x0a => return ((b'0' + sc - 1) as char).to_string(),
        0x0b => "0",
        0x0c => "MINUS",
        0x0d => "EQUALS",
        0x0e => "BACKSPACE",
        0x0f => "TAB",
        0x1a => "LBRACKET",
        0x1b => "RBRACKET",
        0x1c => "RETURN",
        0x1d => "LCONTROL",
        0x27 => "SEMICOLON",
        0x28 => "APOSTROPHE",
        0x29 => "GRAVE",
        0x2a => "LSHIFT",
        0x2b => "BACKSLASH",
        0x33 => "COMMA",
        0x34 => "PERIOD",
        0x35 => "SLASH",
        0x36 => "RSHIFT",
        0x37 => "MULTIPLY",
        0x38 => "LALT",
        0x39 => "SPACE",
        0x3a => "CAPSLOCK",
        0x3b..=0x44 => return format!("F{}", sc - 0x3a),
        0x45 => "NUMLOCK",
        0x46 => "SCROLL",
        0x47 => "NUMPAD7",
        0x48 => "NUMPAD8",
        0x49 => "NUMPAD9",
        0x4a => "SUBTRACT",
        0x4b => "NUMPAD4",
        0x4c => "NUMPAD5",
        0x4d => "NUMPAD6",
        0x4e => "ADD",
        0x4f => "NUMPAD1",
        0x50 => "NUMPAD2",
        0x51 => "NUMPAD3",
        0x52 => "NUMPAD0",
        0x53 => "DECIMAL",
        0x57 => "F11",
        0x58 => "F12",
        0x9c => "NUMPADENTER",
        0x9d => "RCONTROL",
        0xb5 => "DIVIDE",
        0xb8 => "RALT",
        0xc7 => "HOME",
        0xc8 => "UP",
        0xc9 => "PGUP",
        0xcb => "LEFT",
        0xcd => "RIGHT",
        0xcf => "END",
        0xd0 => "DOWN",
        0xd1 => "PGDN",
        0xd2 => "INSERT",
        0xd3 => "DELETE",
        _ => return format!("0x{sc:02X}"),
    };
    n.to_string()
}

/// The name of a binding on screen 5 (`FUN_1000ce40`): `Key` → [`scancode_name`]; `Button(n)` →
/// `"Btn n"`; `Axis` → `UP`/`DOWN`/`LEFT`/`RIGHT` or the axis name.
pub fn binding_name(l: Binding) -> String {
    use crate::input::{Sense, AXIS_X, AXIS_Y};
    match l {
        Binding::Nothing => "Empty".to_string(),
        Binding::Key(sc) => scancode_name(sc),
        Binding::Button(n) => format!("Btn {n}"),
        Binding::Mouse(n) => format!("Mouse {n}"),
        Binding::Pov { index, direction } => format!("POV{index} {direction}"),
        Binding::Axis { axis, sense, .. } => {
            let negative = sense == Sense::Negative;
            match axis {
                e if e as usize == AXIS_Y => if negative { "UP" } else { "DOWN" }.to_string(),
                e if e as usize == AXIS_X => if negative { "LEFT" } else { "RIGHT" }.to_string(),
                e => format!("Axis {e}{}", if negative { "-" } else { "+" }),
            }
        }
    }
}

/// Whether two bindings conflict on screen 5. The original compares the 1-byte code
/// (`FUN_10031c80`); for an axis that is the axis and its side.
fn same_binding(a: Binding, b: Binding) -> bool {
    match (a, b) {
        (Binding::Nothing, _) | (_, Binding::Nothing) => false,
        (
            Binding::Axis {
                axis: e1,
                sense: s1,
                ..
            },
            Binding::Axis {
                axis: e2,
                sense: s2,
                ..
            },
        ) => e1 == e2 && s1 == s2,
        _ => a == b,
    }
}

/// The 3 items of the *attract* menu (screen 6, `FUN_10043200`).
pub const MENU_ITEMS_ATRATIVO: &[Item] = &[
    item("Practice", Action::Screen(CAR_SETUP_7)),
    item("Options", Action::Screen(OPTIONS)),
    item("Quit Game", Action::ConfirmOutput),
];

/// The 5 items of Championship (screen 42) as constructor `FUN_1004ce00` writes them; what is shown
/// comes from [`championship_items`].
pub const CHAMPIONSHIP_ITEMS: &[Item] = &[
    item("New Sprint", Action::NewSeason(0)),
    item("Continue Sprint", Action::Screen(EMAIL_LIST)),
    item("New Endurance", Action::NewSeason(1)),
    item("Continue Endurance", Action::Screen(EMAIL_LIST)),
    item("Main Menu", Action::Screen(MAIN_MENU)),
];

/// The items shown on screen 42: the drawing `FUN_1004ca60` rewrites them depending on whether a
/// team is signed in each championship (Endurance `DAT_1023e33c`, Sprint `DAT_1021f20c`).
pub fn championship_items(sprint: bool, endurance: bool) -> Vec<Item> {
    let new_s = item("New Sprint", Action::NewSeason(0));
    let new_e = item("New Endurance", Action::NewSeason(1));
    let cont_s = item("Continue Sprint", Action::ContinueSeason(0));
    let cont_e = item("Continue Endurance", Action::ContinueSeason(1));
    let exit = item("Main Menu", Action::Screen(MAIN_MENU));
    match (sprint, endurance) {
        (false, false) => vec![new_e, new_s, exit],
        (true, false) => vec![new_e, cont_s, new_s, exit],
        (false, true) => vec![cont_e, new_s, new_e, exit],
        (true, true) => vec![cont_e, cont_s, new_e, new_s, exit],
    }
}

/// The 5 items of Select Track (screen 18, constructor `FUN_1003dba0`). *Weather* always says
/// "Weather" (the value is shown by the icon).
pub const SELECT_ITEMS_TRACK: &[Item] = &[
    item("Select", Action::OpenRace),
    item("Weather", Action::WithoutAction),
    Item {
        label: Label::SelectTrackHour,
        action: Action::WithoutAction,
    },
    Item {
        label: Label::SelectTrackPits,
        action: Action::Screen(CAR_SETUP_ADJUSTMENT),
    },
    item("Back", Action::Screen(SELECT_CAR)),
];

/// The (EN) names of the 20 tracks of the fixed table `0x1024e360` (20 records of `0x21` B, built
/// by `FUN_1001c7e0`). The index is the track number.
pub const TRACK_NAMES: [&str; 20] = [
    "",
    "Test Track",
    "Maison Blanche",
    "Tertre Rouge",
    "Bugatti",
    "Arnage",
    "Antares (Night)",
    "Le Mans",
    "Antares (Day)",
    "Mulsanne",
    "Secret Track",
    "",
    "Maison Blanche 2",
    "Tertre Rouge 2",
    "",
    "Arnage 2",
    "Antares (Night) 2",
    "",
    "Antares (Day) 2",
    "Mulsanne 2",
];

/// The tracks available at start (byte `+0x20` = 1, `FUN_1001c7e0`): 2..9. The others open with the
/// cups, on loading a game or with a code.
pub const AVAILABLE_TRACKS_IN_START: [u32; 8] = [2, 3, 4, 5, 6, 7, 8, 9];
/// The 5 opened by the cups (`DAT_1024e50c/52d/56f/5d2/5f3`).
pub const CUP_TRACKS: [u32; 5] = [12, 13, 15, 18, 19];
/// The one opened only by `alltracksplease` (`DAT_1024e590`).
pub const CODE_TRACK: u32 = 16;

/// The (EN) name of track `number` ([`TRACK_NAMES`]); `""` outside the table.
pub fn track_name(number: u32) -> &'static str {
    TRACK_NAMES.get(number as usize).copied().unwrap_or("")
}

/// The 5 lines of Select Car + Car Setup (screen 11, `FUN_1003b450`): page 1 is line 0.
pub const SELECT_ITEMS_CAR: &[Item] = &[
    item("Select Car", Action::WithoutAction),
    item("Transmission", Action::WithoutAction),
    item("Traction Control", Action::WithoutAction),
    item("Brake Assist", Action::WithoutAction),
    item("Speedo", Action::WithoutAction),
];

/// The items of Car Setup (Adjust) (screen 27, `FUN_1004bf50`): the basic ones plus the expanded
/// form (tyres, fuel, downforce, steering).
pub const CAR_ITEMS_SETUP_ADJUSTMENT: &[Item] = &[
    item("Transmission", Action::WithoutAction),
    item("Traction Control", Action::WithoutAction),
    item("Brake Assist", Action::WithoutAction),
    item("Speedo", Action::WithoutAction),
    item("Tyres", Action::WithoutAction),
    item("Fuel Level", Action::WithoutAction),
    item("Downforce", Action::WithoutAction),
    item("Steering", Action::WithoutAction),
];

/// The items of 10 (`FUN_100353f0`) without reverse cups: the 3 lists and *Back* (→ 41). The texts
/// and the open reverse cups come from [`Menus::items`] (`cup_cycle`).
pub const TIME_ITEMS_ATTACK: &[Item] = &[
    Item {
        label: Label::Cup(0),
        action: Action::ChooseCup(0),
    },
    Item {
        label: Label::Cup(1),
        action: Action::ChooseCup(1),
    },
    Item {
        label: Label::Cup(2),
        action: Action::ChooseCup(2),
    },
    item("Back", Action::Screen(ARCADE)),
];

/// The 4 items of 24 (the cup centre; the drawing `FUN_10037fb0` cuts the constructor's 5 to 4).
/// The first becomes *Re-Race* depending on the state.
pub const CUP_CENTER_ITEMS: &[Item] = &[
    item("Race", Action::CupRace),
    item("Change Car", Action::Screen(CAR_SETUP)),
    item(
        "Save Game",
        Action::OpenSaveWith {
            mode: SaveMode::Save,
            previous: CUP_CENTER,
        },
    ),
    item("Back", Action::Screen(TIME_ATTACK_CHALLENGE)),
];

/// The 2 items of 25 (`FUN_100389c0`): *Race* (the gate) and *Back* (→ 24).
pub const CHALLENGE_ITEMS_TRACK: &[Item] = &[
    item("Race", Action::OpenCupRace),
    item("Back", Action::Screen(CUP_CENTER)),
];

/// The 2 items of 26 (`FUN_1003e9c0`): *Select* (←/→ turn the carousel, Enter opens the gate) and
/// *Back* (→ 24).
pub const TIME_ATTACK_ITEMS_TRACK: &[Item] = &[
    item("Select", Action::OpenCupRace),
    item("Back", Action::Screen(CUP_CENTER)),
];

/// The items of New Season / Championship (screen 13): constructor `FUN_10051710` sets 6, and the
/// drawing `FUN_10051370` cuts them to 5 on entry (`DAT_101f3564`).
pub const CHAMPIONSHIP_ITEMS_SEASON: &[Item] = &[
    item("New Season", Action::Screen(NEXT_RACE)),
    item("View E-mails", Action::Screen(EMAIL_LIST)),
    item("View Results Table", Action::Screen(STANDINGS)),
    item(
        "Save Game",
        Action::OpenSaveWith {
            mode: SaveMode::Save,
            previous: CHAMPIONSHIP_SEASON,
        },
    ),
    item("Main Menu", Action::Screen(MAIN_MENU)),
];

/// The items of Next Race (screen 40): constructor `FUN_100521a0` sets 4 (style 2, 5 visible), and
/// the update `FUN_10051a30` gives their destinations: *Qualify*, *Race*, the car setup and *Back*.
pub const NEXT_RACE_ITEMS: &[Item] = &[
    item("Qualify (1 Lap)", Action::WithoutAction),
    item("Race", Action::OpenChampionshipRace),
    item(
        "Car Setup",
        Action::ScreenWithPrevious {
            screen: CAR_SETUP_ADJUSTMENT,
            previous: NEXT_RACE,
        },
    ),
    item("Back", Action::ReturnFromNextRace),
];

/// The items of an e-mail with a contract offer (class 0/6).
pub const EMAIL_ITEMS_OFFER: &[Item] = &[
    item("Sign for Team", Action::SignTeam),
    item("View Car", Action::Screen(VIEW_CAR)),
    item("Back", Action::Screen(EMAIL_LIST)),
];

/// The items of a "continue" e-mail (class 1/2/3/8). The destination of *Continue* is decided by
/// [`Menus::email_screen`]; *Back* returns to the list.
pub const EMAIL_ITEMS_CONTINUE: &[Item] = &[
    item("Continue", Action::Screen(EMAIL_LIST)),
    item("Back", Action::Screen(EMAIL_LIST)),
];

/// The items of an e-mail without action (class 4/9).
pub const EMAIL_ITEMS_BACK: &[Item] = &[item("Back", Action::Screen(EMAIL_LIST))];

/// The items of a 24 Hours offer (`FUN_10056130`, buttons 0/1/2): *Sign for Team* → the question;
/// *View Car* → screen 17; *Back* → the list.
pub const ITEMS_EMAIL_OFFER_LE_MANS: &[Item] = &[
    item("Sign for Team", Action::SignTeam),
    item("View Car", Action::Screen(CAR_SETUP_17)),
    item("Back", Action::Screen(EMAIL_LIST)),
];

/// The durations of screen 16 (`FUN_100537f0`, `0x1005385f`) in ticks of 1/30 s: 12 min, 24 min, 1
/// h, 2 h, 24 h.
pub const DURATIONS_LE_MANS: [u32; 5] = [0x5460, 0xa8c0, 0x1_a5e0, 0x3_4bc0, 0x27_8d00];
/// The 24 h in ticks (`0x278d00`): the numerator of TIME_SCALE `+0x20e54`.
pub const DURATION_24_H_IN_TICKS: u32 = 0x27_8d00;
/// The labels of the *Duration* list (`0x10087258/70/88/a0/b8`).
pub const LABELS_DURATION_LE_MANS: [&str; 5] = [
    "Duration 12 Mins",
    "Duration 24 Mins",
    "Duration 1 Hour",
    "Duration 2 Hours",
    "Duration 24 Hours",
];
/// The items of Le Mans Track (screen 16; constructor `FUN_10053ee0`: 5, style 2, 5 visible):
/// *Qualify (1 Lap)* / *(3 Laps)*, *Race*, *Duration*, the car setup and *Back*.
pub const ITEMS_LE_MANS_TRACK: &[Item] = &[
    item("Qualify (1 Lap)", Action::WithoutAction),
    item("Race", Action::OpenRaceLeMans),
    item("Duration 12 Mins", Action::WithoutAction),
    item(
        "Car Setup",
        Action::ScreenWithPrevious {
            screen: CAR_SETUP_ADJUSTMENT,
            previous: LE_MANS_TRACK,
        },
    ),
    item("Main Menu", Action::Screen(MAIN_MENU)),
];

/// The items of *Welcome Aboard!* of the 24 Hours: *Continue* → screen 16 (*Le Mans Track*);
/// *Back*.
pub const ITEMS_EMAIL_CONTINUE_LE_MANS: &[Item] = &[
    item("Continue", Action::Screen(LE_MANS_TRACK)),
    item("Back", Action::Screen(EMAIL_LIST)),
];

/// The options of an e-mail by class: `0/6` = offer · `1/2/3/8` = continue · `4/9` (and the rest) =
/// only back.
pub fn email_options(class: u8) -> &'static [Item] {
    match class {
        0 | 6 | 10..=15 => EMAIL_ITEMS_OFFER,
        1 | 2 | 3 | 8 => EMAIL_ITEMS_CONTINUE,
        _ => EMAIL_ITEMS_BACK,
    }
}

/// The 50 screens: number, name, functions, background and text.
pub const SCREENS: [DescribedScreen; SCREEN_NUMBER] = [
    screen(
        0,
        "Main menu",
        0x1004_8290,
        0x1004_8730,
        Some("no4.f24"),
        2,
        5,
        Confirmation::Detailed,
        ITEMS_MAIN_MENU,
        &[
            "Le Mans 24 Hours",
            "Arcade",
            "Championship",
            "Driver History",
            "Options",
            "Quit Game",
            "Are You Sure?",
            "Save Game Before Quitting?",
            "Up/Down - Move Menu",
            "Enter - Select",
        ],
    ),
    screen(
        1,
        "Video Options",
        0x1003_0790,
        0x1003_07e0,
        Some("loadsave.f24"),
        // Style 2 and 5 visible: constructor `FUN_10030960` (`0x101f167c = 2`, `0x101f1680 = 5`).
        2,
        5,
        Confirmation::Detailed,
        VIDEO_ITEMS_OPTIONS,
        // The footer is `"Left/Right - Select"` on items 0/1 and `"Enter - Select"` on 2.
        &[
            "Video Options",
            "Adapter",
            "Resolution",
            "Back",
            "Left/Right - Select",
            "Enter - Select",
        ],
    ),
    // Style 2 and 5 visible: constructor `FUN_1002d8d0` (`0x101f1910 = 2`, `0x101f1914 = 5`).
    screen(
        2,
        "Sound Options",
        0x1002_d220,
        0x1002_d610,
        Some("loadsave.f24"),
        2,
        5,
        Confirmation::Identified,
        SOUND_ITEMS_OPTIONS,
        &["Sound Options", "Increase", "Decrease", "Main Menu"],
    ),
    screen(
        3,
        "Controller Options",
        0x1002_f250,
        0x1002_f330,
        Some("loadsave.f24"),
        2,
        5,
        Confirmation::Identified,
        CONTROLLER_ITEMS_OPTIONS,
        &[
            "Controller Options",
            "Increase",
            "Decrease",
            "Calibration",
            "Main Menu",
        ],
    ),
    screen(
        4,
        "Car Setup (Challenge/Time Attack)",
        0x1003_5a00,
        0x1003_5e40,
        Some("no4.f24"),
        0,
        0,
        Confirmation::Identified,
        &[],
        &[
            "Car Setup",
            "Class",
            "Speed",
            "Acceleration",
            "Brake",
            "Handling",
            "Change Car",
            "New Car Available",
            "Automatic",
            "Manual",
            "Traction Control",
            "Brake Assist",
            "Km/h",
            "Mph",
        ],
    ),
    screen(
        5,
        "Define Keys",
        0x1003_38b0,
        0x1003_3990,
        Some("loadsave.f24"),
        // Style 2 and 5 visible: `0x101f20cc = 2`, `0x101f20d0 = 5` (`FUN_10033b70`).
        2,
        5,
        Confirmation::Identified,
        ITEMS_SETS_KEYS,
        &[
            "Define Keys",
            "Waiting for Input",
            "Change Key",
            "You Must Define All Keys",
        ],
    ),
    screen(
        6,
        "Menu MAIN MENU (attract)",
        0x1004_3200,
        0x1004_32e0,
        Some("no4.f24"),
        2,
        3,
        Confirmation::Identified,
        MENU_ITEMS_ATRATIVO,
        &["MAIN MENU", "Quit Game", "Are You Sure?"],
    ),
    screen(
        7,
        "Car Setup (Select Car)",
        0x1003_8b10,
        0x1003_8e60,
        Some("no4.f24"),
        0,
        0,
        Confirmation::Identified,
        &[],
        &[
            "Car Setup",
            "Select Car",
            "Class",
            "Speed",
            "Acceleration",
            "Brake",
            "Handling",
        ],
    ),
    screen(
        8,
        "Video Detail Options",
        0x1002_fad0,
        0x1002_fb60,
        Some("loadsave.f24"),
        // Style 2 and 5 visible: constructor `FUN_1002fce0` (`0x101f2888 = 2`, `0x101f288c = 5`).
        // The items depend on *install*, see [`Menus::items`].
        2,
        5,
        Confirmation::Detailed,
        VIDEO_ITEMS_DETAIL,
        &[
            "Video Detail Options",
            "Bilinear",
            "Mipmapping",
            "Car Specular",
            "Lens Flare",
            "Particle Fx",
            "Car Detail",
            "Skid Marks",
            "Track Light",
            "Force 2MB Textures",
            "Back",
            "Left/Right - Select",
            "Enter - Select",
        ],
    ),
    screen(
        9,
        "E-mail (the list)",
        0x1005_6130,
        0x1005_64e0,
        Some("laptop.f24"),
        0,
        0,
        Confirmation::Identified,
        &[],
        &["E-mail", "Press Enter to read highlighted message."],
    ),
    screen(
        10,
        "Time Attack / Challenge",
        0x1003_4b00,
        0x1003_51d0,
        Some("no2.f24"),
        2,
        5,
        Confirmation::Identified,
        TIME_ITEMS_ATTACK,
        &["Time Attack", "Challenge", "New Cup Available"],
    ),
    screen(
        11,
        "Select Car + Car Setup",
        0x1003_b450,
        0x1003_b7a0,
        Some("no4.f24"),
        0,
        5,
        Confirmation::Detailed,
        SELECT_ITEMS_CAR,
        &[
            "Select Car",
            "Class",
            "Speed",
            "Acceleration",
            "Brake",
            "Handling",
            "Change Car",
            "Car Setup",
            "Automatic",
            "Manual",
            "Traction Control",
            "Brake Assist",
            "Km/h",
            "Mph",
            "Left/Right - Change Car",
            "Up/Down - Cycle",
            "Left/Right - Select",
            "Enter - Next",
        ],
    ),
    screen(
        12,
        "E-mail (the open e-mail)",
        0x1004_f8a0,
        0x1004_ffd0,
        Some("laptop.f24"),
        0,
        3,
        Confirmation::Detailed,
        &[],
        &[
            "Sign for Team",
            "View Car",
            "Back",
            "Continue",
            "New Season",
        ],
    ),
    screen(
        13,
        "New Season / Championship",
        0x1005_11a0,
        0x1005_1370,
        Some("no3.f24"),
        2,
        5,
        Confirmation::Identified,
        CHAMPIONSHIP_ITEMS_SEASON,
        &[
            "New Season",
            "Race",
            "View E-mails",
            "View Results Table",
            "Save Game",
            "Main Menu",
        ],
    ),
    screen(
        14,
        "Car Setup (championship) / View Car",
        0x1004_d0a0,
        0x1004_d490,
        Some("no4.f24"),
        0,
        0,
        Confirmation::Identified,
        &[],
        &[
            "Car Setup",
            "Test Car",
            "View Car",
            "Class",
            "Speed",
            "Acceleration",
            "Brake",
            "Handling",
        ],
    ),
    screen(
        15,
        "Championship Standings",
        0x1005_08b0,
        0x1005_0990,
        // `DAT_1024ff40 + 0x354` (id 71) on top (0..160) and at the bottom (358..480); the middle
        // is black.
        Some("no4.f24"),
        2,
        0,
        Confirmation::Identified,
        &[],
        &["After Race", "Championship Standings"],
    ),
    screen(
        16,
        "Le Mans Track",
        0x1005_37f0,
        0x1005_3ae0,
        // The background is sprite 62; `track7.f24` is the map, centred at (516, 241).
        Some("track.f24"),
        2,
        5,
        Confirmation::Detailed,
        ITEMS_LE_MANS_TRACK,
        &[
            "Le Mans",
            "Le Mans Track",
            "Up/Down - Move Menu",
            "Enter - Select",
            "Left/Right - Select",
            "Left/Right - Cycle",
        ],
    ),
    screen(
        17,
        "Car Setup (championship)",
        0x1005_4320,
        0x1005_46c0,
        Some("no4.f24"),
        0,
        0,
        Confirmation::Identified,
        &[],
        &["Car Setup", "Test Car", "View Car"],
    ),
    screen(
        18,
        "Select Track",
        0x1003_cd40,
        0x1003_d1c0,
        Some("track.f24"),
        2,
        5,
        Confirmation::Detailed,
        SELECT_ITEMS_TRACK,
        &[
            "Select Track",
            "Weather",
            "Time",
            "Pits",
            "Back",
            "Midnight",
            "Sunrise",
            "Midday",
            "Sunset",
            "Pits Off",
            "Amateur",
            "Professional",
            "Enter - Race",
        ],
    ),
    screen(
        19,
        "Select Track (variant)",
        0x1005_a3c0,
        0x1005_a710,
        Some("track.f24"),
        2,
        0,
        Confirmation::Identified,
        &[],
        &["Select Track", "Previous", "Select"],
    ),
    screen(
        20,
        "Load / Save Game",
        0x1004_4970,
        0x1004_4c60,
        Some("loadsave.f24"),
        2,
        5,
        Confirmation::Identified,
        &[],
        &[
            "Load Game",
            "Save Game",
            "Empty",
            "Overwrite",
            "Delete Game",
            "No Games To Load",
            "No Games To Delete",
        ],
    ),
    // Screen 21 is the progress page of *Driver History*. It has no background in the table: the
    // drawing `FUN_10042150` loads its own image.
    screen(
        21,
        "Driver History (progress)",
        0x1004_1f90,
        0x1004_2150,
        None,
        2,
        0,
        Confirmation::Identified,
        &[],
        &["Driver History", "- Cycle", "Enter - Back"],
    ),
    screen(
        22,
        "Replays",
        0x1003_fb60,
        0x1003_fe50,
        Some("no2.f24"),
        2,
        5,
        Confirmation::Identified,
        &[],
        &[
            "View Lap Replay",
            "View Race Replay",
            "Save Replay",
            "No Lap Replays to View",
            "No Race Replays To View",
            "No Race Replays to Save",
            "Enter Name Of Save:",
        ],
    ),
    // Screen 23 is the multiplayer *Select Car* + *Car Setup*, out of scope.
    DescribedScreen {
        number: 23,
        name: "Car Setup (Car Not Available)",
        update: 0x1005_7a50,
        drawing: 0x1005_7f50,
        background: Some("no4.f24"),
        style: 0,
        visible: 0,
        confirmation: Confirmation::Detailed,
        items: &[],
        texts: &[
            "Car Not Available",
            "Select Car",
            "Class",
            "Speed",
            "Acceleration",
            "Brake",
            "Handling",
            "Left/Right - Change Car",
            "Enter - Select",
            "Car Setup",
            "Up/Down - Cycle",
            "Left/Right - Select",
        ],
        scope: Scope::Multiplayer,
    },
    screen(
        24,
        "Time Attack / Challenge (New Car)",
        0x1003_7d50,
        0x1003_7fb0,
        Some("no3.f24"),
        2,
        4,
        Confirmation::Identified,
        CUP_CENTER_ITEMS,
        &["Time Attack", "Challenge", "New Car Available"],
    ),
    screen(
        25,
        "Challenge Track",
        0x1003_8510,
        0x1003_85e0,
        Some("track.f24"),
        2,
        // `FUN_100389c0`: `_DAT_101f5460 = 5`.
        5,
        Confirmation::Identified,
        CHALLENGE_ITEMS_TRACK,
        &["Challenge Track", "Load Track Failed", "Error"],
    ),
    screen(
        26,
        "Select Track (result)",
        0x1003_e0b0,
        0x1003_e2e0,
        Some("track.f24"),
        2,
        // `FUN_1003e9c0`: `_DAT_101f56f4 = 5`.
        5,
        Confirmation::Identified,
        TIME_ATTACK_ITEMS_TRACK,
        &["Select Track", "Completed", "Position", "Completed and Won"],
    ),
    screen(
        27,
        "Car Setup (Adjust)",
        0x1004_bf50,
        0x1004_c390,
        Some("no3.f24"),
        0,
        8,
        Confirmation::Detailed,
        CAR_ITEMS_SETUP_ADJUSTMENT,
        &[
            "Car Setup",
            "Adjust",
            "Soft Slicks",
            "Hard Slicks",
            "Fuel Level",
            "Downforce",
            "Low",
            "Medium",
            "High",
            "Steering",
            "Slow",
            "Normal",
            "Fast",
        ],
    ),
    screen(
        28,
        "Select Mode",
        0x1003_ee80,
        0x1003_f130,
        Some("no4.f24"),
        2,
        0,
        Confirmation::Identified,
        &[],
        &["Select Mode", "Load Pro Le Mans", "Load Amateur Le Mans"],
    ),
    screen(
        29,
        "Challenge/Time Attack winner",
        0x1003_75f0,
        0x1003_7700,
        Some("winarc.f24"),
        2,
        0,
        Confirmation::Identified,
        &[],
        // `FUN_10037700`; its item (*Next Cup*, `FUN_10037c70`) is never drawn. The classes and the
        // 6 languages are in `crate::trophies`.
        &[
            "Congratulations!",
            "Challenge Winner!",
            "Time Attack Winner!",
            "Enter - Next",
        ],
    ),
    screen(
        30,
        "Season Results",
        0x1005_2bd0,
        0x1005_2f20,
        // Like 15: `no4` (`DAT_1024ff40 + 0x354`) at 0..160 and 358..480, the middle is black.
        Some("no4.f24"),
        2,
        0,
        Confirmation::Identified,
        &[],
        &["Season Results"],
    ),
    screen(
        31,
        "Le Mans Results",
        0x1005_6af0,
        0x1005_6b80,
        // Like 15: `no4` (`DAT_1024ff40 + 0x354`) at 0..160 and 358..480, the middle is black.
        Some("no4.f24"),
        2,
        0,
        Confirmation::Identified,
        &[],
        &["Le Mans Results"],
    ),
    screen(
        32,
        // The demo (`..\data\demo.dat`): unreachable in the installed game, see
        // `select_track_demo.rs`.
        "Select Track (demo)",
        0x1003_a480,
        0x1003_a700,
        Some("track.f24"),
        2,
        5,
        Confirmation::Detailed,
        crate::select_track_demo::SELECT_ITEMS_TRACK_DEMO,
        &[
            "Select Track",
            "Select",
            "Weather",
            "Back",
            "Previous",
            "Next",
        ],
    ),
    screen(
        33,
        "Telemetry",
        0x1004_9e80,
        0x1004_a0a0,
        Some("no3.f24"),
        2,
        5,
        Confirmation::Detailed,
        TELEMETRY_ITEMS,
        &[
            "Telemetry",
            "Speed",
            "Lat Accn",
            "Long Accn",
            "Toggle Graphs/Stats",
            "Move Forward/Back",
            "Speed Profile",
            "G Diagram",
            "Distance",
        ],
    ),
    screen(
        34,
        "Sprint/Endurance champion",
        0x1005_2460,
        0x1005_26d0,
        Some("winspr.f24"),
        2,
        0,
        Confirmation::Identified,
        &[],
        // `FUN_100526d0`; backgrounds `winspr` (77) / `winend` (76) / `lose` (79) in
        // `crate::trophies` (here the first one); its item (*Back*) is never drawn.
        &[
            "Congratulations!",
            "Champion",
            "Game Over",
            "Better Luck Next Time!",
            "Enter - Next",
        ],
    ),
    screen(
        35,
        "Le Mans champion",
        0x1005_70d0,
        0x1005_7200,
        Some("winlemans.f24"),
        2,
        0,
        Confirmation::Identified,
        &[],
        // `FUN_10057200`; backgrounds `winlemans` (73) / `lose` (79) in `crate::trophies`.
        &[
            "Congratulations!",
            "Le Mans 24 Hours",
            "Champion",
            "GT1 Winner!",
            "GT2 Winner!",
            "Prototype Winner!",
            "Game Over",
            "Better Luck Next Time!",
            "Enter - Next",
        ],
    ),
    screen(
        36,
        "Player Name (first start)",
        0x1004_68b0,
        0x1004_6a80,
        Some("lang.f24"),
        2,
        0,
        Confirmation::Identified,
        // Constructor `0x10047520` makes 1 item that is never drawn: here, no items.
        &[],
        // The first one is what the app shows as the title: the text of phase 2 (`0x10086344`,
        // drawn at `0x10046d0c`).
        &[
            "Enter Player Name",
            "English",
            "Français",
            "Deutsch",
            "Español",
            "Italiano",
            "Português",
        ],
    ),
    screen(
        37,
        "Calibration (wheel)",
        0x1002_e4d0,
        0x1002_ea50,
        Some("no3.f24"),
        2,
        5,
        Confirmation::Identified,
        CALIBRATION_ITEMS,
        &["Calibration", "Increase", "Decrease"],
    ),
    screen(
        38,
        "Lap Records (modes)",
        0x1004_35e0,
        0x1004_3700,
        None,
        2,
        5,
        Confirmation::Detailed,
        LAP_ITEMS_RECORDS,
        &[
            "Lap Records",
            "Arcade",
            "Amateur",
            "Professional",
            "Prototype",
            "Classes",
            "Modes",
        ],
    ),
    screen(
        39,
        "Lap Records",
        0x1004_75b0,
        0x1004_77b0,
        Some("no3.f24"),
        2,
        5,
        Confirmation::Detailed,
        FASTEST_ITEMS_LAP_RECORDS,
        &["Lap Records"],
    ),
    screen(
        40,
        "Next Race",
        0x1005_1a30,
        0x1005_1c60,
        Some("track.f24"),
        2,
        5,
        Confirmation::Identified,
        NEXT_RACE_ITEMS,
        &[
            "Next Race",
            "Qualify (1 Lap)",
            "Qualify (3 Laps)",
            "Race",
            "Car Setup",
            "Back",
            "Cycle",
        ],
    ),
    screen(
        41,
        "Arcade",
        0x1003_44f0,
        0x1003_4620,
        Some("no2.f24"),
        2,
        // `FUN_10034710`: `_DAT_101f7da0 = 5` (5 visible rows, although there are only 4 items).
        5,
        Confirmation::Detailed,
        ARCADE_ITEMS,
        &[
            "Arcade",
            "Challenge",
            "Time Attack",
            "Practice",
            "Main Menu",
        ],
    ),
    screen(
        42,
        "Championship",
        0x1004_c660,
        0x1004_ca60,
        Some("no4.f24"),
        2,
        5,
        Confirmation::Identified,
        CHAMPIONSHIP_ITEMS,
        &[
            "Championship",
            "New Sprint",
            "Continue Sprint",
            "New Endurance",
            "Continue Endurance",
            "Main Menu",
        ],
    ),
    screen_mj(43, "Multiplayer", 0x1005_9390, 0x1005_94c0),
    screen(
        44,
        "Options",
        0x1004_8bd0,
        0x1004_8ce0,
        Some("no3.f24"),
        2,
        5,
        Confirmation::Detailed,
        OPTIONS_ITEMS,
        &[
            "Options",
            "Video Options",
            "Sound Options",
            "Controller Options",
            "Video Detail Options",
            "Select Language",
            "Main Menu",
        ],
    ),
    screen(
        45,
        "Driver History (+ cheats)",
        0x1004_05e0,
        0x1004_0750,
        Some("no3.f24"),
        2,
        5,
        Confirmation::Detailed,
        DRIVER_ITEMS_HISTORY,
        &["Driver History", "Enter Player Name"],
    ),
    screen(
        46,
        "Load / Save Game (name)",
        0x1004_5e80,
        0x1004_5fc0,
        Some("no2.f24"),
        2,
        0,
        Confirmation::Identified,
        SAVE_ITEMS_GAME_NAME,
        &[
            "Load/Save Game",
            "Enter Player Name",
            "Overwrite Unsaved Data?",
        ],
    ),
    screen_mj(47, "Multiplayer (track)", 0x1005_9800, 0x1005_9ad0),
    screen_mj(48, "Waiting Room", 0x1005_b080, 0x1005_b370),
    screen_mj(49, "Waiting Room (variant)", 0x1005_bc10, 0x1005_bcb0),
];

/// The background (the `.f24` of the `.pck`) of the screen; `None` if it sets none (the previous
/// one stays).
pub fn screen_background(screen: u8) -> Option<&'static str> {
    SCREENS.get(screen as usize).and_then(|e| e.background)
}

//
// 3. Menu sounds and messages (data)
//

/// Escape sound in a list: `tchoc03.wav` (id 11 = `0xb`; `FUN_1001aa00`). The same sound plays when
/// changing screen and when opening the race.
pub const ESCAPE_SOUND: u16 = 11;
/// Sound of moving in a list, ↑ and ↓: `lightclick02.wav` (id 12 = `0xc`; `FUN_1001aa00`).
pub const MOVE_SOUND: u16 = 12;
/// Sound of changing a value with ←/→ (only when it changes): `gearclunk05.wav` (id 14 = `0xe`;
/// `FUN_1001aa00`, `0x1001af63`).
pub const VALUE_SOUND: u16 = 14;
/// Sound of the results: `crowdcheer01.wav` (id 15; `FUN_10055880`).
pub const RESULT_SOUND: u16 = 15;
/// Sound of changing screen: the same `tchoc03.wav` (id 11; `FUN_10028050`, `0x10028119`).
pub const SOUND_CHANGE_FROM_SCREEN: u16 = ESCAPE_SOUND;

/// The 11 pop-up messages of the frontend (`FUN_10025670`, chosen by `DAT_1024e700`).
pub const MESSAGES: [&str; 11] = [
    "Game Loaded OK",
    "Game Saved OK",
    "Game Deleted OK",
    "Load Game Failed",
    "Save Game Failed",
    "Delete Game Failed",
    "You Must Define All Keys",
    "Replay Saved OK",
    "Save Replay Failed",
    "Connection Killed",
    "File Exists / Choose Another Filename",
];

/// The two words of the confirmation box (`g_szConfirmYes` `0x10086a00` / `g_szConfirmNo`
/// `0x10086a18`, 6 languages each).
pub const SIM_CONFIRMATION: [&str; 6] = ["Yes", "Oui", "Ja", "Sí", "Sì", "Sim"];
/// The 6 forms of "no".
pub const CONFIRMATION_NO: [&str; 6] = ["No", "Non", "Nein", "No", "No", "Não"];

//
// 4. Language and flags
//

/// The 6 languages by index (`DAT_1024f0c0`: 0..5 = EN, FR, DE, ES, IT, PT).
pub const LANGUAGES: [&str; 6] = [
    "English",
    "Français",
    "Deutsch",
    "Español",
    "Italiano",
    "Português",
];

/// The 6 flags, in language order: the ids of screen 36 (`FUN_10046a80`: `DAT_1024ff40 + {0x90,
/// 0x9c, 0xc0, 0xcc, 0xd8, 0xe4}`).
pub const FLAGS: [&str; 6] = [
    "britain.f24",
    "france.f24",
    "germany.f24",
    "spain.f24",
    "italy.f24",
    "portugal.f24",
];

/// The weather icons of screen 18 by index `+0x20e4c` (0..3), from the drawing `FUN_1003d1c0`: 0
/// sun (id 67), 1 rain (69), 2 and 3 the other two.
pub const WEATHER_ICONS: [&str; 4] = ["sun.f24", "rain.f24", "fog.f24", "storm.f24"];

/// The icon of the clear sky at night (`moonstars.f24`, id 31).
pub const NIGHT_ICON: &str = "moonstars.f24";

/// The icon of `weather` on screen 18: with a clear sky (0), `moonstars` if the track is 6 or 16
/// (*Antares (Night)*) or the time is midnight.
pub fn weather_icon(weather: u32, track: u32, day_hour: u32) -> &'static str {
    match weather {
        0 if track == 6 || track == 16 || day_hour == 0 => NIGHT_ICON,
        c => WEATHER_ICONS[(c as usize).min(3)],
    }
}

/// The `WCOND` fields that `FUN_10026450` (`0x10026587..0x100265f5`) leaves in the globals for
/// each line it reads: those of **the drawn condition** (the loop exits on it), or those of the
/// file's last one if the draw hits none. They start at 0 (`frontend.dll` globals).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct JuneWsWeather {
    /// `DAT_101e29f4`: column `R` (rain).
    pub rain: u32,
    /// `DAT_101e29f8`: column `F` (fog).
    pub fog: u32,
    /// `DAT_101e29fc`: column `L` (lightning).
    pub lightning: u32,
    /// `_DAT_101e2a04`: column `FogDist`.
    pub fog_distance: f32,
    /// `DAT_101e2a00`: column `RainDensity` (the 4th of the 5 integers after `FogDist`).
    pub rain_density: u32,
}

impl JuneWsWeather {
    /// The fields of one `WCOND` line.
    pub fn of(c: &lm24_data::ws::WeatherCondition) -> Self {
        Self {
            rain: u32::from(c.rain),
            fog: u32::from(c.fog),
            lightning: u32::from(c.lightning),
            fog_distance: c.fog_distance,
            rain_density: c.rain_density,
        }
    }
}

/// The weather icon of **screen 16** (*Le Mans Track*, `FUN_10053ae0` `0x10053bcd..0x10053c4a`):
/// it does not read the time of day or `+0x20e4c`, only the drawn `june.ws` condition
/// ([`JuneWsWeather`]): lightning -> `storm` (id 70); rain with `RainDensity == 0x4b0` -> `sp1`
/// (id 42, `+0x1f8`), other rain -> `rain` (69); fog with `FogDist <= 0.5` -> `fog` (68); the rest
/// (clear sky and light fog) -> `sun` (67).
pub fn icon_16(t: &JuneWsWeather) -> &'static str {
    if t.lightning != 0 {
        "storm.f24"
    } else if t.rain != 0 {
        if t.rain_density == 0x4b0 {
            "sp1.f24"
        } else {
            "rain.f24"
        }
    } else if t.fog != 0 && !(0.5 < t.fog_distance) {
        "fog.f24"
    } else {
        "sun.f24"
    }
}

//
// 5. The state shared with the race (structure +0x…)
//

/// The race gate: the value of `+0x1c` (`DAT_006c9fd0` in `lemans.exe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    /// `< 3`: the menus.
    Menus,
    /// `== 3`: the race.
    Race,
    /// `-1`: quit.
    Exit,
}

/// Where the race was opened from; each path of the original prepares different fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaceOrigin {
    /// Screen 18 (*Select Track*): `FUN_1003cd40`, session type 0 and time 14:00.
    SelectTrack,
    /// *Test Car* of screens 14/17 (`FUN_1004d0a0`/`FUN_10054320`), type 0, with the track
    /// (`+0x20c7c`): 4 on 14, 7 on 17.
    CarSetup {
        track: u32,
        /// The active career (`DAT_1021f200`), which 14 copies to `+0x20c74`.
        region: u8,
        /// `DAT_1023e4b8` ([`Career::mode_eb30`] of Endurance), which 14 reads into `+0x20e5c`.
        endurance_eb30: u32,
    },
    /// Screen 40 (*Next Race*, championship): `FUN_10051a30`, type 9/10 → 3/4.
    NextRace {
        /// `true` = *Sprint* (region 0 → type 3), `false` = *Endurance* (region 1 → 4).
        sprint: bool,
    },
    /// *Load … Le Mans* of screen 28 (`FUN_1003eb20`): the snapshot resumes a race in progress
    /// (`+0x1c = 3`, `+0x209dc = 10`, `+0x20c44 = 0`).
    ResumeLeMans,
    /// *Race* of 25 / *Select* of 26 (`FUN_1001f570`): Challenge (type 2) or Time Attack (type 1),
    /// with a grid of 8 and the cup race.
    Cup(CupData),
    /// The **4 car codes** of screen **45** (`Toyota1999`/`1999Audi`/`19BMW99`/`Deboracing`,
    /// `FUN_10040750`): a type **0** race at Le Mans with only the code's car
    /// ([`crate::car_codes::TestBlock`]). It is the only path to cars 20/80/81/73.
    CarCode {
        /// `+0x20e04` = `+0x20c84` = `+0x20d44` (`0x14`, `0x50`, `0x51` or `0x49`).
        car: u32,
    },
    /// *Race* of screen 16 (`FUN_100537f0` case 1 → `FUN_10024160`): type 5, track 7.
    LeMans {
        /// `+0x20e44`: the duration in ticks of 1/30 s ([`DURATIONS_LE_MANS`]).
        ticks: u32,
    },
}

/// What the gate prepares for the race.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorFields {
    /// `+0x20e44`: the gate sets it to 1.
    pub e44: u32,
    /// `+0x20e58`: the gate sets it to 0.
    pub e58: u32,
    /// `+0x20e54`: the gate sets it to 0.
    pub e54: u32,
    /// `+0x20c78`: the gate sets it to 0.
    pub c78: u32,
    /// `+0x20c44`: the gate sets it to 0.
    pub c44: u32,
}

impl Default for DoorFields {
    fn default() -> Self {
        Self {
            e44: 0,
            e58: 0,
            e54: 0,
            c78: 0,
            c44: 0,
        }
    }
}

/// The three fields the gate writes without a second player (`+0x20c74 == 0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnePlayer {
    /// `+0x20e78` = **1**.
    pub e78: u32,
    /// `+0x20e6c` = **1**.
    pub e6c: u32,
    /// `+0x20e68` = **0,5**.
    pub e68: f32,
}

impl Default for OnePlayer {
    fn default() -> Self {
        Self {
            e78: 0,
            e6c: 0,
            e68: 0.0,
        }
    }
}

/// The race grid: `+0x20c80` (count), `+0x20c84` and `+0x20d44` (the sorted copy).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// `+0x20c80`: how many cars.
    pub car_number: u32,
    /// `+0x20c84`: the car ids ([`GRID_PLACES`]).
    pub cars: [u32; GRID_PLACES],
    /// `+0x20d44`: the copy/starting order. During the race `lemans.exe` rewrites it with the
    /// running order.
    pub start_order: [u32; GRID_PLACES],
}

/// Places of each grid list in the frontend block: `+0x20c84..+0x20d44` and `+0x20d44..+0x20e04`
/// have `0x30` dwords each.
pub const GRID_PLACES: usize = 0x30;

impl Default for Grid {
    fn default() -> Self {
        Self {
            car_number: 0,
            cars: [0; GRID_PLACES],
            start_order: [0; GRID_PLACES],
        }
    }
}

/// The gearbox (`+0x20e70`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transmission {
    /// Automatic (`0`).
    Automatic,
    /// Manual (`1`).
    Manual,
}

/// The speedometer (`+0x20e74`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speedometer {
    /// Km/h (`0`).
    Kmh,
    /// Mph (`1`).
    Mph,
}

/// The tyres of the expanded Car Setup (screen 27, `+0x20e64`, `FUN_1004bf50`: 0..3, no wrap).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tires {
    /// *Hard Slicks* (`0`).
    Hard,
    /// *Soft Slicks* (`1`).
    Soft,
    /// *Intermediates* (`2`).
    Intermediate,
    /// *Wets* (`3`).
    Rain,
}

impl Tires {
    /// The four in the original's order.
    pub const ALL: [Tires; 4] = [
        Tires::Hard,
        Tires::Soft,
        Tires::Intermediate,
        Tires::Rain,
    ];
    /// The English text (`0x100873a8`, `0x10087390`, `0x100873c0`, `0x100873d8`).
    pub fn label(self) -> &'static str {
        ["Hard Slicks", "Soft Slicks", "Intermediates", "Wets"][self as usize]
    }
}

impl Downforce {
    /// The three in the original's order (`+0x20e6c` 0..2).
    pub const ALL: [Downforce; 3] = [Downforce::Low, Downforce::Mean, Downforce::High];
    /// The English text (`0x10087450`, `0x10087438`, `0x10087420`).
    pub fn label(self) -> &'static str {
        ["Low", "Medium", "High"][self as usize]
    }
}

impl Direction {
    /// The three in the original's order (`+0x20e78` 0..2).
    pub const ALL: [Direction; 3] = [Direction::Slow, Direction::Normal, Direction::Fast];
    /// The English text (`0x10087498`, `0x100874c8`, `0x100874b0`).
    pub fn label(self) -> &'static str {
        ["Steering - Slow", "Steering - Normal", "Steering - Fast"][self as usize]
    }
}

/// Moves one step in a list without wrap (←/→ on screen 27).
fn braked_step<T: Copy + PartialEq>(all: &[T], current: T, right: bool) -> T {
    let i = all.iter().position(|v| *v == current).unwrap_or(0);
    let j = if right {
        (i + 1).min(all.len() - 1)
    } else {
        i.saturating_sub(1)
    };
    all[j]
}

/// Downforce (screen 27: *Low*/*Medium*/*High*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Downforce {
    /// Low.
    Low,
    /// Medium.
    Mean,
    /// High.
    High,
}

/// Steering (screen 27: *Slow*/*Normal*/*Fast*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Slow.
    Slow,
    /// Normal.
    Normal,
    /// Fast.
    Fast,
}

/// The car settings edited by screens 11 and 27.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarAdjustments {
    /// `+0x20e70`: the gearbox.
    pub box_: Transmission,
    /// `+0x20e7c`: traction control.
    pub traction_control: bool,
    /// `+0x20e80`: brake assistance.
    pub brake_assist: bool,
    /// `+0x20e74`: the speedometer.
    pub speedometer: Speedometer,
    /// The tyres (screen 27).
    pub tires: Tires,
    /// `+0x20e68`: the fuel (screen 27; fraction `0.1`..=`1.0`).
    pub fuel: f32,
    /// Downforce (screen 27).
    pub downforce: Downforce,
    /// Steering (screen 27).
    pub direction: Direction,
}

impl Default for CarAdjustments {
    /// The defaults without `lemans.ini`: `FUN_10019140` (the 1st `frontend_init`) sets `+0x20e64 =
    /// 1`, `+0x20e68 = 1.0`, `+0x20e6c = 1`, `+0x20e74 = 0`, `+0x20e78 = 1`, `+0x20e7c = 1` (traction
    /// **on**) and `+0x20e80 = 0`; the box `+0x20e70` keeps the `0` of the `RtlZeroMemory` of the
    /// exe's `Globals_BEGIN` (`0x6eae24 = 0`).
    fn default() -> Self {
        Self {
            box_: Transmission::Automatic,
            traction_control: true,
            brake_assist: false,
            speedometer: Speedometer::Kmh,
            tires: Tires::Soft,
            fuel: 1.0,
            downforce: Downforce::Mean,
            direction: Direction::Normal,
        }
    }
}

/// The pits of the *Pits* line of *Select Track*: *Off*/*Amateur*/*Professional*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pits {
    /// No pits (`0`): the race starts at once.
    TurnedOff,
    /// *Amateur* (`1`).
    Amateur,
    /// *Professional* (`2`).
    Professional,
}

impl Pits {
    /// The three values, in order.
    pub const ALL: [Pits; 3] = [Pits::TurnedOff, Pits::Amateur, Pits::Professional];

    /// The index in the line (0..2).
    pub fn index(self) -> u32 {
        match self {
            Pits::TurnedOff => 0,
            Pits::Amateur => 1,
            Pits::Professional => 2,
        }
    }

    /// `true` if the pits are not off (with pits, Enter on screen 18 opens Car Setup 27).
    pub fn on(self) -> bool {
        !matches!(self, Pits::TurnedOff)
    }
}

/// The time of day at which a race from screen 18 starts (`FUN_1003cd40` writes `0xc4e0` = 50 400 =
/// 14:00).
pub const RACE_HOUR_IN_SCREEN_18: u32 = 0xc4e0;

/// The race duration chosen in the menu. The engine only has the rule `lap > race_laps`; the
/// duration goes into [`crate::laps::ProgressConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaceDuration {
    /// No limit (the race does not end by laps).
    WithoutLimit,
    /// A duration in minutes (12 = the short race; 1440 = 24 h).
    Minutes(u32),
}

impl Default for RaceDuration {
    fn default() -> Self {
        Self::WithoutLimit
    }
}

impl RaceDuration {
    /// The options the menu cycles through with the `L` key.
    pub const OPTIONS: [RaceDuration; 3] = [
        RaceDuration::WithoutLimit,
        RaceDuration::Minutes(12),
        RaceDuration::Minutes(1440),
    ];

    /// The text for the menu footer.
    pub fn label(self) -> &'static str {
        match self {
            RaceDuration::WithoutLimit => "no limit",
            RaceDuration::Minutes(12) => "12 min",
            RaceDuration::Minutes(1440) => "24 h",
            RaceDuration::Minutes(_) => "min",
        }
    }

    /// The next option (cycling).
    pub fn next(self) -> Self {
        let i = Self::OPTIONS.iter().position(|d| *d == self).unwrap_or(0);
        Self::OPTIONS[(i + 1) % Self::OPTIONS.len()]
    }

    /// The laps of the race for a reference lap of `lap_s` seconds. `WithoutLimit` → `i32::MAX`;
    /// with minutes → rounded up.
    pub fn laps(self, lap_s: f32) -> i32 {
        match self {
            RaceDuration::WithoutLimit => i32::MAX,
            RaceDuration::Minutes(m) => {
                let total = (m as f32 * 60.0 / lap_s.max(1.0)).ceil() as i64;
                total.clamp(1, i32::MAX as i64) as i32
            }
        }
    }
}

/// `DAT_006ea9c0[0..32]` at engine start (`0x45090f/0x450919/0x450924`: 150, 150, 150; the others
/// stay 0).
pub const START_TARGETS: [i32; 32] = {
    let mut a = [0; 32];
    a[0] = 150;
    a[1] = 150;
    a[2] = 150;
    a
};

/// The game state the race reads: the shared fields, with their address in `lemans.exe` when known.
#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    /// `+0x1c` (`0x6c9fd0`): the gate.
    pub state: Door,
    /// `+0x209d8` (`0x6ea98c`): the session type (0 = ad hoc race, 1 = Time Attack, 2 = Challenge,
    /// 3 = Sprint, 4 = Endurance, 5 = the 24 Hours, 8 = demo, 9/10/11 = qualifying).
    pub session_kind: u32,
    /// `+0x20e48`: the qualifying laps (1 or 3), written by *Qualify* on screens 16/40
    /// ([`Game::write_qualifying`]).
    pub qualifying_laps: u32,
    /// `+0x20c7c` (`0x6eac30`): the track number (1..40 → `trackNN`).
    pub track_number: u32,
    /// `+0x20e04` (`0x6eadb8`): the player's car (id/model).
    pub player_car: u32,
    /// `+0x20e4c` (`0x6eae00`): the weather (index).
    pub weather: u32,
    /// `+0x20e50` (`0x6eae04`): the time of day, in seconds.
    pub day_hour: u32,
    /// `+0x20c74`: number of players (`0` = one).
    pub players: u32,
    /// What the gate writes (`+0x20e44`, `+0x20e58`, `+0x20e54`, `+0x20c78`, `+0x20c44`).
    pub fields: DoorFields,
    /// The three single-player fields (`+0x20e78`, `+0x20e6c`, `+0x20e68`).
    pub one_player: OnePlayer,
    /// The four factors `FUN_1003cd40` sets to `0.5` (`+0x20e0c`, `+0x20e18`, `+0x20e14`,
    /// `+0x20e10`).
    pub factors: [f32; 4],
    /// The grid.
    pub grid: Grid,
    /// The car settings (screens 11 and 27).
    pub adjustments: CarAdjustments,
    /// The cup mode: `false` = Challenge, `true` = Time Attack (chooses type 2/1 and the text of
    /// screen 29).
    pub time_attack: bool,
    /// Demo mode (`attract`; session type 8).
    pub atrativo: bool,
    /// The race duration chosen in the menu.
    pub duration: RaceDuration,
    /// `+0x20e5c`: the Le Mans mode chosen on screen 28 (0 = *Amateur*, 1 = *Professional*).
    pub mode_le_mans: u32,
    /// The result of `rand()` that `FUN_100180c0` uses in `+0x20c44` (8/9/10). Neutral: 0 (→ 9).
    pub attract_rand: i32,
    /// `DAT_101e0544`: the state of the CRT `rand()`; feeds `attract_rand`.
    pub attract_prng: crate::attract_24h::CrtRand,
    /// `+0x10` of the shared block: `rand() % 1000` of `FUN_10019140` (the first `frontend_init`).
    pub seed_0x10: u32,
    /// The loading screen chosen by `frontend_init` (`0x10019a00..`: even `rand()` → `load3.f24`,
    /// odd → `load1.f24`): 3 or 1; 0 before it.
    pub loading_screen: u8,
    /// `DAT_101ef40c`: the `june.ws` condition drawn at the end of `frontend_init`
    /// ([`Game::draw_time_condition`]); starts at 0.
    pub time_101ef40c_condition: u32,
    /// The globals `DAT_101e29f4..2a04` that the same draw leaves ([`JuneWsWeather`]); the icon of
    /// screen 16 comes from them ([`icon_16`]).
    pub june_ws_weather: JuneWsWeather,
    /// `+0x20e60` (= `DAT_006eae14` in the engine, the rain class): 0 the heaviest, 3 no rain. It
    /// is the same memory in `lemans.exe`, so it survives from one race to the next.
    pub rain_20e60: u32,
    /// `+0x20a0c..+0x20a88` = `DAT_006ea9c0[0..32]` in the engine: the clock times of the Time
    /// Attack. Only that gate writes them.
    pub targets_20a0c: [i32; 32],
    /// `DAT_1024de40`: the 24 Hours mode stored by screen 28 (`FUN_1003ee80`, only on the way to
    /// screen 9), which `FUN_10024160` copies to `+0x20e5c`.
    pub mode_le_mans_1024de40: u32,
    /// The `+0x20c44` with which `FUN_10024cf0` returns (types 5/11: [`Game::sky_is_24h_rain`];
    /// 9/3/10/4: [`n9_10_sky_index`]; cups, 1/2: that of the gate). `None` = not computed.
    pub frontend_exit_sky: Option<u32>,
    /// The race was opened by a car code ([`RaceOrigin::CarCode`]): the branch writes
    /// `+0x20e64 = 1` (the tyres) without being the *Test Car* (`+0x20c78 = 0`).
    pub code_race: bool,
}

/// `FUN_10026450` (end of `frontend_init`, `0x10019e46..0x10019e5a`, with `rand() % 100`): walks
/// the `WCOND` of `june.ws` by probability and returns the index.
pub fn june_ws_condition(weights: &[u32], r: i32) -> Option<usize> {
    let mut sum: i64 = 0;
    for (k, &p) in weights.iter().enumerate() {
        sum += i64::from(p);
        if i64::from(r) < sum {
            return Some(k);
        }
    }
    None
}

/// The table `local_8c[0..0x23]` of `FUN_10024cf0`.
const FRONTEND_EXIT_SKY: [u32; 35] = [
    0xd, 0xf, 0x1b, 0x1c, 0x1d, 0x1b, 0x1c, 0x1d, 0x10, 0x11, 0x12, 1, 2, 3, 4, 0x13, 0x14, 0x13, 0x14,
    5, 6, 7, 8, 9, 10, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x13, 0x14, 0x1e, 0x1f,
];

/// The `+0x20c44` of sessions 9/3/10/4 (`FUN_10024cf0`): from the track (`+0x20c7c`), the weather
/// (`+0x20e4c`), `+0x20e60` and, outside tracks 6/16, the time of day of the round.
pub fn n9_10_sky_index(
    track: u32,
    weather: u32,
    e60: u32,
    day_time: u8,
    mut rand: impl FnMut() -> i32,
) -> Option<u32> {
    let t = &FRONTEND_EXIT_SKY;
    let mut r = |n: i32| rand().rem_euclid(n) as usize;
    // Night (tracks 6/16, or time of day 1); the base of weather 0 changes (0x11 / 0xf).
    let night = |base0: usize, r: &mut dyn FnMut(i32) -> usize| match weather {
        0 => Some(t[r(2) + base0]),
        1 => Some(if e60 == 0 { 0x1f } else { 0x1e }),
        2 => Some(0x21),
        3 => Some(0x20),
        _ => None,
    };
    // Day "0" (track 8, or time of day 0).
    let day = |r: &mut dyn FnMut(i32) -> usize| match weather {
        0 => Some(t[r(4) + 0xb]),
        1 => Some(if e60 == 0 { t[r(3) + 8] } else { t[r(2)] }),
        2 => Some(0xc),
        3 => Some(t[r(3) + 5]),
        _ => None,
    };
    if track == 6 || track == 0x10 {
        return night(0x11, &mut r);
    }
    if track == 8 {
        return day(&mut r);
    }
    match day_time {
        1 => night(0xf, &mut r),
        0 => day(&mut r),
        2 => match weather {
            0 => Some(t[r(3) + 0x13]),
            1 => Some(t[r(3) + 0x19]),
            2 => Some(0xc),
            3 => Some(t[r(3) + 2]),
            _ => None,
        },
        _ => match weather {
            0 => Some(t[r(3) + 0x16]),
            1 => Some(t[r(3) + 0x1c]),
            2 => Some(0xc),
            3 => Some(t[r(3) + 2]),
            _ => None,
        },
    }
}

/// `+0x20e60` of Practice (end of `FUN_10024860`, `0x10024bcf..`): weather 3 → 0, 1 → 1, otherwise
/// 3.
pub fn practice_rain(weather: u32) -> u32 {
    match weather {
        3 => 0,
        1 => 1,
        _ => 3,
    }
}

/// The tyres at the start (end of `FUN_10024cf0`, `0x100253ae..0x1002541c`): the rain `+0x20e60`
/// asks for *Soft Slicks* (3 and 2), *Intermediates* (1) or *Wets* (0).
pub fn rain_tires(chosen: u32, e60: u32) -> u32 {
    let requests = match e60 {
        2 | 3 => 1,
        1 => 2,
        _ => 3,
    };
    if chosen < 2 && requests < 2 {
        chosen
    } else {
        requests
    }
}

/// The tuning a race starts with ([`Game::race_tuning`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaceTuning {
    /// `+0x20e64` (0..=3, the order of [`Tires::ALL`]).
    pub tires: u32,
    /// `+0x20e68`.
    pub fuel: f32,
    /// `+0x20e6c`.
    pub downforce: u32,
    /// `+0x20e78`.
    pub direction: u32,
}

/// `+0x20e60` of sessions 5/0xb (`0x10025358..0x100253a9`) from `+0x20e58` (the condition): 1 → 2;
/// 2..=3 → 1; 4..=6 → 0; others → 3.
pub fn condition_rain(e58: u32) -> u32 {
    match e58 {
        1 => 2,
        2..=3 => 1,
        4..=6 => 0,
        _ => 3,
    }
}

impl Game {
    /// The beginning of the first `frontend_init` (`FUN_100196a0`, with `+0x18 == 0`):
    /// `srand(time(0))` and the `rand()` calls before the profile start.
    pub fn seed_frontend_init(&mut self, now: u32) {
        self.attract_prng.srand(now);
        self.attract_prng.srand(now);
        self.seed_0x10 = self.attract_prng.rand() % 1000;
        self.loading_screen = if self.attract_prng.rand() & 1 == 0 { 3 } else { 1 };
    }

    /// The beginning of the next `frontend_init` calls (`+0x18 != 0`: returning from a race):
    /// `srand(time(0))` (`0x10019727`) and the loading screen draw.
    pub fn seed_return_to_frontend(&mut self, now: u32) {
        self.attract_prng.srand(now);
        self.loading_screen = if self.attract_prng.rand() & 1 == 0 { 3 } else { 1 };
    }

    /// The end of `frontend_init` (`0x10019e46`): `FUN_10026450(june.ws, rand() % 100)` with the
    /// CRT `rand()` ([`Game::attract_prng`]).
    ///
    /// Each `WCOND` read writes the icon globals ([`Game::june_ws_weather`]) before adding its
    /// weight, so those of the drawn condition stay (or those of the last one, with no draw).
    pub fn draw_time_condition(&mut self, conditions: &[lm24_data::ws::WeatherCondition]) {
        let r = (self.attract_prng.rand() % 100) as i32;
        let mut sum: i64 = 0;
        for (k, c) in conditions.iter().enumerate() {
            self.june_ws_weather = JuneWsWeather::of(c);
            sum += i64::from(c.start_chance);
            if i64::from(r) < sum {
                self.time_101ef40c_condition = k as u32;
                return;
            }
        }
    }

    /// `FUN_10024cf0` in sessions 5 and 0xb (from `frontend_exit` `0x1001a370`): `+0x20c44 = 0`
    /// (`0x10025302`), `+0x20e58 = DAT_101ef40c` and the resulting rain.
    pub fn sky_is_24h_rain(&mut self) {
        if !matches!(self.session_kind, 5 | 11) {
            return;
        }
        self.fields.c44 = 0;
        self.fields.e58 = self.time_101ef40c_condition;
        self.rain_20e60 = condition_rain(self.time_101ef40c_condition);
        self.frontend_exit_sky = Some(0);
    }

    /// **The tyres when signing in the 24 Hours** (the end of `FUN_10055ee0`, the *Yes* of *Sign
    /// for Team*): `+0x20e64` comes from the globals of the drawn `june.ws` condition
    /// ([`Game::june_ws_weather`]): lightning -> 3 (*Wets*); no rain -> 1 (*Soft Slicks*); rain with
    /// `RainDensity != 0x4b0` -> 3; rain `0x4b0` -> 2 (*Intermediates*). It is written even with no
    /// e-mail selected (outside the `if (-1 < DAT_1024dcbd)`).
    pub fn tires_of_24h_signing(&mut self) {
        let t = &self.june_ws_weather;
        let i = if t.lightning != 0 {
            3
        } else if t.rain == 0 {
            1
        } else if t.rain_density != 0x4b0 {
            3
        } else {
            2
        };
        self.adjustments.tires = Tires::ALL[i];
    }

    /// The race tuning. The original's gate saves the player's 4 fields (`FUN_1001c720`),
    /// overwrites them and the return restores them (`FUN_1001c770`); here the player's settings
    /// are never overwritten.
    pub fn race_tuning(&self) -> RaceTuning {
        let [tires, fuel, downforce, direction] = self.player_tuning();
        let mut r = RaceTuning {
            tires,
            fuel: f32::from_bits(fuel),
            downforce,
            direction,
        };
        let test_car = self.session_kind == 0 && self.fields.c78 == 1;
        let fixed = match self.session_kind {
            0 => test_car || self.players == 0,
            1 | 2 | 3 | 9 => true,
            _ => false,
        };
        if fixed {
            (r.fuel, r.downforce, r.direction) = (0.5, 1, 1);
        }
        if test_car || (self.session_kind == 0 && self.code_race) {
            r.tires = 1;
        }
        let by_rain = !matches!(self.session_kind, 4 | 5 | 10 | 11)
            && (self.session_kind != 0 || self.players != 1);
        if by_rain {
            r.tires = rain_tires(r.tires, self.rain_20e60);
        }
        // The start of `frontend_exit` (`FUN_1001a370`): fuel `0.0` → `0x3e4ccccd` (0.2).
        if r.fuel == 0.0 {
            r.fuel = f32::from_bits(0x3e4c_cccd);
        }
        r
    }

    /// **The first 8 `u32` of the `0x50` block of `lemans.ini`** (`+0x20e64..+0x20e80`: tyres, fuel
    /// as `f32` bits, downforce, box, speedometer, steering, traction, brake), as `FUN_10018cf0`
    /// writes them from the live memory. **Improvement:** they are always the player's. The original
    /// also writes at the end of `frontend_exit` (`0x1001a659`), with the gate open, when the live
    /// memory still holds the tuning the race imposes (`FUN_1001c770` only restores it on the
    /// return): closing the game in the middle of a cup left the cup's tuning in `lemans.ini` (and a
    /// fuel of 0 turned into 0.2), which the next start read as the player's.
    pub fn tuning_block(&self) -> [u32; 8] {
        let a = &self.adjustments;
        let [tires, fuel, downforce, direction] = self.player_tuning();
        [
            tires,
            fuel,
            downforce,
            a.box_ as u32,
            a.speedometer as u32,
            direction,
            u32::from(a.traction_control),
            u32::from(a.brake_assist),
        ]
    }

    /// **The inverse of [`Game::tuning_block`]**: `FUN_100186d0` reads the 11 `u32` of the `0x50`
    /// block into `+0x20e64..` at start; here the 8 the rewrite keeps in [`Game::adjustments`] (the
    /// `+0x20e84/88/8c` have no field and the profile writes back the ones it read). Box,
    /// speedometer, traction and brake: `≠ 0` switches on. **Deviation:** an index outside the list
    /// (tyres > 3, downforce or steering > 2), which the original never writes, leaves the setting
    /// as it was instead of indexing out of bounds.
    pub fn apply_tuning_block(&mut self, b: &[u32]) {
        let a = &mut self.adjustments;
        let Some(b) = b.get(..8) else { return };
        if let Some(&t) = Tires::ALL.get(b[0] as usize) {
            a.tires = t;
        }
        a.fuel = f32::from_bits(b[1]);
        if let Some(&d) = Downforce::ALL.get(b[2] as usize) {
            a.downforce = d;
        }
        a.box_ = if b[3] != 0 { Transmission::Manual } else { Transmission::Automatic };
        a.speedometer = if b[4] != 0 { Speedometer::Mph } else { Speedometer::Kmh };
        if let Some(&d) = Direction::ALL.get(b[5] as usize) {
            a.direction = d;
        }
        a.traction_control = b[6] != 0;
        a.brake_assist = b[7] != 0;
    }

    /// **The 4 live fields of the tuning** (`+0x20e64/68/6c/78`, the fuel as `f32` bits), as
    /// `FUN_1001c720` copies them into [`Championship::saved_tuning`]. In the rewrite the live state
    /// is always that of [`Game::adjustments`]: the tuning the race imposes is in [`RaceTuning`].
    pub fn player_tuning(&self) -> [u32; 4] {
        let a = &self.adjustments;
        [
            a.tires as u32,
            a.fuel.to_bits(),
            a.downforce as u32,
            Direction::ALL.iter().position(|d| *d == a.direction).unwrap_or(1) as u32,
        ]
    }

    /// The `0x6eae14` a race ended with stays in `+0x20e60` (the same memory): the next race that
    /// does not write it starts from there.
    pub fn rain_race_end(&mut self, e14: u32) {
        self.rain_20e60 = e14;
    }
}

impl Default for Game {
    fn default() -> Self {
        Self {
            state: Door::Menus,
            session_kind: 0,
            qualifying_laps: 0,
            track_number: 1,
            player_car: 0,
            weather: 0,
            day_hour: RACE_HOUR_IN_SCREEN_18,
            players: 0,
            fields: DoorFields::default(),
            one_player: OnePlayer::default(),
            // `FUN_00450320` `0x450812..0x450832`.
            factors: [1.0, 5.0, 1.0, 1.0],
            grid: Grid::default(),
            adjustments: CarAdjustments::default(),
            time_attack: false,
            atrativo: false,
            duration: RaceDuration::default(),
            mode_le_mans: 0,
            attract_rand: 0,
            attract_prng: crate::attract_24h::CrtRand::default(),
            seed_0x10: 0,
            loading_screen: 0,
            time_101ef40c_condition: 0,
            june_ws_weather: JuneWsWeather::default(),
            rain_20e60: 3,
            targets_20a0c: START_TARGETS,
            mode_le_mans_1024de40: 0,
            frontend_exit_sky: None,
            code_race: false,
        }
    }
}

/// `FUN_10024860` (called by `FUN_10024cf0` in `frontend_exit` `0x1001a370` when the session type
/// is 0, Practice): the index of the `.coN` from the track, the weather and `rand()`.
pub fn practice_sky_index(
    weather: u32,
    hour: u32,
    track: u32,
    mut rand: impl FnMut() -> i32,
) -> u32 {
    const T: [u32; 29] = [
        0x13, 0x14, 0x1e, 0x1f, 5, 6, 7, 0x15, 0x16, 0x17, 0x1b, 0x1c, 0x1d, 8, 9, 10, 0x18, 0x19,
        0x1a, 1, 2, 3, 4, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12,
    ];
    // `rand() % n` in C (the CRT `rand()` is ≥ 0).
    let mut r = |n: i32| (rand().rem_euclid(n)) as usize;
    let mut c44 = match (weather, hour) {
        (0, 1) => T[r(3) + 4],
        (1, 1) => T[r(3) + 7],
        (0, 2) => T[r(4) + 0x13],
        (1, 2) => T[r(6) + 0x17],
        (2, 2) => 0xc,
        (3, 2) => T[r(3) + 10],
        (0, 3) => T[r(3) + 0xd],
        (1, 3) => T[r(3) + 0x10],
        (0, 0) => T[r(2)],
        (1, 0) => T[r(2) + 2],
        (2, 0) => 0x21,
        (3, 0) => 0x20,
        _ => 0,
    };
    if track == 6 || track == 16 {
        c44 = match weather {
            0 => T[r(2)],
            1 => T[r(2) + 2],
            2 => 0x21,
            _ => 0x20,
        };
    }
    c44
}

/// The three tables of `FUN_10021a70`/`FUN_100223f0` for Sprint (`DAT_100933a8`, `DAT_100933d0`,
/// `DAT_100933f8`, 10 `float` each).
pub const SPRINT_FACTORS: [[u32; 10]; 3] = [
    [0x3f33_3333; 10],
    [0x3f38_51ec; 10],
    [0x3f4c_cccd; 10],
];

/// The championship factors (the end of `FUN_10021a70` and `FUN_100223f0`), in the order of
/// [`Game::factors`] (`+0x20e0c`, `+0x20e18`, `+0x20e14`, `+0x20e10`).
pub fn championship_factors(region: u8, round: usize, e18: f32, endurance_eb30: u32) -> [f32; 4] {
    let f = f32::from_bits;
    let (e0c, e10, e14) = if region == 1 {
        if endurance_eb30 == 0 {
            (f(0x3f33_3333), f(0x3f33_3333), f(0x3f4c_cccd))
        } else {
            (f(0x3f4c_cccd), f(0x3f4c_cccd), f(0x3f66_6666))
        }
    } else {
        let r = round.min(9);
        (f(SPRINT_FACTORS[0][r]), f(SPRINT_FACTORS[1][r]), f(SPRINT_FACTORS[2][r]))
    };
    [e0c, e18, e14, e10]
}

/// `FUN_10023f80`: the factors `[+0x20e0c, +0x20e10, +0x20e14]` by duration (`+0x20e44`, in ticks)
/// and by `+0x20e5c`.
pub fn duration_factors(ticks: u32, e5c: u32) -> Option<[f32; 3]> {
    let f = f32::from_bits;
    let all = |v: u32| Some([f(v); 3]);
    if e5c == 0 {
        return match ticks {
            0x5460 => all(0x3f38_51ec),
            0xa8c0 => all(0x3f40_0000),
            0x1_a5e0 => all(0x3f4c_cccd),
            0x3_4bc0 => all(0x3f59_999a),
            0x27_8d00 => all(0x3f66_6666),
            _ => None,
        };
    }
    match ticks {
        0x5460 | 0xa8c0 => Some([f(0x3f61_47ae), f(0x3f51_eb85), f(0x3f4c_cccd)]),
        0x1_a5e0 => Some([f(0x3f5c_28f6), f(0x3f59_999a), f(0x3f51_eb85)]),
        0x3_4bc0 => Some([f(0x3f66_6666), f(0x3f61_47ae), f(0x3f59_999a)]),
        0x27_8d00 => all(0x3f66_6666),
        _ => None,
    }
}

impl Game {
    /// Prepares the race as the original does: writes the fields and only then opens the gate
    /// (`state = Race`).
    pub fn open_race(&mut self, origin: RaceOrigin) {
        // (`+0x20a0c..` is not cleared here: only the Time Attack gate writes it.)
        if self.atrativo {
            // Attract branch (`DAT_1028e968 != 0`): `FUN_100180c0` instead of the normal
            // preparation.
            self.prepare_attract_24h();
            self.state = Door::Race;
            return;
        }
        // The sky of a previous `frontend_exit` does not apply to this race. `+0x20e60` stays: it
        // is shared memory.
        self.frontend_exit_sky = None;
        self.code_race = matches!(origin, RaceOrigin::CarCode { .. });
        match origin {
            RaceOrigin::SelectTrack => {
                // `FUN_1003cd40`: the fields in the order it writes them.
                self.grid.car_number = 1;
                self.grid.cars[0] = self.player_car;
                self.grid.start_order[0] = self.player_car;
                self.fields = DoorFields {
                    e44: 1,
                    e58: 0,
                    e54: 0,
                    c78: 0,
                    c44: 0,
                };
                self.factors = [0.5; 4];
                if self.players == 0 {
                    self.one_player = OnePlayer {
                        e78: 1,
                        e6c: 1,
                        e68: 0.5,
                    };
                }
                self.session_kind = 0;
                self.day_hour = RACE_HOUR_IN_SCREEN_18;
            }
            RaceOrigin::CarSetup {
                track,
                region,
                endurance_eb30,
            } => {
                // *Test Car* of screen 14 (`UpdateViewCar` `0x1004d0a0`, Enter on page 1): the
                // team's car alone (`+0x20c80 = 1`, `+0x20c84 = +0x20e04`).
                self.grid.car_number = 1;
                self.grid.cars[0] = self.player_car;
                self.grid.start_order[0] = self.player_car;
                self.track_number = track;
                self.weather = 0;
                self.day_hour = 0xc4e0;
                self.fields = DoorFields {
                    e44: 1,
                    e58: 2,
                    e54: 0,
                    c78: 1,
                    c44: 1,
                };
                self.one_player = OnePlayer {
                    e78: 1,
                    e6c: 1,
                    e68: 0.5,
                };
                self.session_kind = 0;
                if track == 7 {
                    // *Test Car* of screen 17 (`FUN_10054320`): `+0x20c74 = 1` and `+0x20e5c =
                    // DAT_1024de40` (`0x10054554`).
                    self.players = 1;
                    self.mode_le_mans = self.mode_le_mans_1024de40;
                } else {
                    // That of 14 (`0x1004d2de..0x1004d31b`): `+0x20c74 = (i8) DAT_1021f200` and
                    // `+0x20e5c = 1` only with region 1 and `DAT_1023e4b8 == 1`.
                    self.players = u32::from(region);
                    self.mode_le_mans = u32::from(region == 1 && endurance_eb30 == 1);
                }
            }
            RaceOrigin::NextRace { sprint } => {
                // `FUN_10051a30`: writes 9/10 and then 3/4. The final value is 3 (Sprint, region 0)
                // or 4 (Endurance, region 1).
                self.session_kind = if sprint { 3 } else { 4 };
                // The grid of `FUN_100223f0` was already written by the caller
                // (`Menus::open_championship_race`).
                self.fields = DoorFields {
                    e44: 1,
                    e58: 0,
                    e54: 0,
                    c78: 0,
                    c44: 0,
                };
            }
            RaceOrigin::LeMans { ticks } => {
                // `FUN_10024160` (`0x10024313`): type 5 (`+0x209d8`), track 7 (`+0x20c7c`), the
                // duration in `+0x20e44`, TIME_SCALE `+0x20e54 = 0x278d00 / duration` and the
                // starting time.
                self.session_kind = 5;
                self.track_number = 7;
                self.day_hour = 0xc4e0;
                self.weather = 0;
                let ticks = ticks.max(1);
                self.write_24h_track(ticks);
                self.duration = RaceDuration::Minutes(ticks / (30 * 60));
            }
            RaceOrigin::CarCode { car } => {
                // `FUN_10040750` (`0x100410c3..0x100411eb`, the `Deboracing` branch; the other 3 are
                // the same): `FUN_1001c720` (keeps the tuning: [`Game::race_tuning`]) and the 22
                // fields. It does not write `+0x20e44` nor the duration: they keep their values.
                let b = crate::car_codes::TestBlock::from_car(car);
                self.player_car = b.e20e04;
                self.grid.car_number = b.e20c80;
                self.grid.cars[0] = b.e20c84;
                self.grid.start_order[0] = b.e20d44;
                self.day_hour = b.e20e50;
                self.fields.e58 = b.e20e58;
                self.fields.e54 = b.e20e54;
                self.fields.c78 = b.e20c78;
                self.fields.c44 = b.e20c44;
                self.track_number = b.e20c7c;
                self.weather = b.e20e4c;
                self.one_player = OnePlayer {
                    e78: b.e20e78,
                    e6c: b.e20e6c,
                    e68: b.e20e68,
                };
                self.mode_le_mans = b.e20e5c;
                self.players = b.e20c74;
                // `[+0x20e0c, +0x20e18, +0x20e14, +0x20e10]`.
                self.factors = [b.e20e0c, b.e20e18, b.e20e14, b.e20e10];
                self.session_kind = b.e209d8;
            }
            RaceOrigin::Cup(d) => self.open_cup_race(d),
            RaceOrigin::ResumeLeMans => {
                // `+0x20c74 = 1` and `+0x20c44 = 0` at the end of `FUN_1003eb20`; the rest already
                // came from the header ([`Game::read_race_header`]).
                self.players = 1;
                self.fields.c44 = 0;
            }
        }
        // `frontend_exit` → `FUN_10024cf0`: the rain of Practice, the sky and the rain of the 24
        // Hours.
        if self.session_kind == 0 {
            self.rain_20e60 = practice_rain(self.weather);
        }
        self.sky_is_24h_rain();
        self.state = Door::Race;
    }

    /// The `0x1b8` header of the `.lma`/`.lmp` (`FUN_0042cbb0`): the shared fields, in the order
    /// `FUN_1003eb20` reads them.
    pub fn race_header(&self) -> [u8; 0x1b8] {
        let mut b = [0u8; 0x1b8];
        let mut put = |o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let n = (self.grid.car_number as usize).min(GRID_PLACES);
        let track = self.track_number;
        put(0, self.seed_0x10);
        put(4, self.session_kind);
        put(8, if track > 0x14 { track - 0x14 } else { track });
        put(0xc, n as u32);
        for i in 0..n {
            put(0x10 + i * 4, self.grid.cars[i]);
            put(0xd0 + i * 4, self.grid.start_order[i]);
        }
        put(0x190, self.player_car);
        put(0x194, self.weather);
        put(0x198, self.day_hour);
        put(0x19c, self.fields.e54);
        let [e0c, e18, e14, e10] = self.factors;
        for (o, v) in [(0x1a0, e14), (0x1a4, e0c), (0x1a8, e10), (0x1ac, e18)] {
            put(o, v.to_bits());
        }
        put(0x1b0, self.fields.e44);
        put(0x1b4, self.mode_le_mans);
        b
    }

    /// The inverse of [`Game::race_header`] (`FUN_1003eb20`). `false`, without changes, if there
    /// are too few bytes or they are not from the 24 Hours.
    pub fn read_race_header(&mut self, b: &[u8]) -> bool {
        if b.len() < 0x1b8 {
            return false;
        }
        let read = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let n = read(0xc) as usize;
        if read(4) != 5 || n == 0 || n > GRID_PLACES {
            return false;
        }
        self.seed_0x10 = read(0);
        self.session_kind = read(4);
        self.track_number = read(8);
        self.grid.car_number = n as u32;
        for i in 0..GRID_PLACES {
            self.grid.cars[i] = read(0x10 + i * 4);
            self.grid.start_order[i] = read(0xd0 + i * 4);
        }
        self.player_car = read(0x190);
        self.weather = read(0x194);
        self.day_hour = read(0x198);
        self.fields.e54 = read(0x19c);
        self.factors = [0x1a4, 0x1ac, 0x1a0, 0x1a8].map(|o| f32::from_bits(read(o)));
        self.fields.e44 = read(0x1b0);
        self.mode_le_mans = read(0x1b4);
        self.duration = RaceDuration::Minutes(self.fields.e44 / (30 * 60));
        true
    }

    /// `FUN_100180c0`: applies [`crate::attract_24h::prepare_24h`] to the state. The player id is
    /// `player_car` (`+0x20e04`).
    pub fn prepare_attract_24h(&mut self) {
        let b = crate::attract_24h::prepare_24h(self.player_car, self.attract_rand);
        self.session_kind = b.e209d8;
        self.players = b.e20c74;
        self.grid.car_number = b.e20c80;
        // `+0x20d44 + slot*4`; a skipped slot (`None`) stays as it was.
        for (slot, id) in b.e20d44.iter().enumerate().take(16) {
            if let Some(id) = id {
                self.grid.start_order[slot] = *id;
            }
        }
        self.fields = DoorFields {
            e44: b.e20e44,
            e58: self.fields.e58,
            e54: b.e20e54,
            c78: b.e20c78,
            c44: b.e20c44,
        };
        self.one_player = OnePlayer {
            e78: b.e20e78,
            e6c: b.e20e6c,
            e68: b.e20e68,
        };
        self.mode_le_mans = b.e20e5c;
        // Order of `factors`: `+0x20e0c`, `+0x20e18`, `+0x20e14`, `+0x20e10`.
        self.factors = [b.e20e0c, b.e20e18, b.e20e14, b.e20e10];
    }

    /// The base of the `.rec` block (`LoadTrackRecords` `0x42be80`, `0x42beb6`): 0 = ARCADE/AMATEUR
    /// tables, 1 = PROFESSIONAL.
    pub fn record_base(&self) -> usize {
        if self.session_kind == 5 {
            usize::from(self.mode_le_mans == 1)
        } else {
            // Pits Professional = (`+0x20c74`, `+0x20e5c`) = (1, 1).
            usize::from(self.pits() == Pits::Professional)
        }
    }

    /// The pits chosen on screen 18 (`FUN_1003cd40`): Off = (`+0x20c74`, `+0x20e5c`) = (0,0),
    /// Amateur = (1,0), Professional = (1,1).
    pub fn pits(&self) -> Pits {
        if self.players == 0 {
            Pits::TurnedOff
        } else if self.mode_le_mans == 1 {
            Pits::Professional
        } else {
            Pits::Amateur
        }
    }

    /// The common tail of `FUN_10024160` and `FUN_10024430`: the time of day `+0x20e50 = 0xc4e0`,
    /// TIME_SCALE `+0x20e54`, the factors, the condition and the player's fields for a 24 Hours
    /// session.
    fn write_24h_track(&mut self, ticks: u32) {
        let ticks = ticks.max(1);
        // `+0x20e5c = DAT_1024de40` (`0x100242fd`, `0x100245d9`).
        self.mode_le_mans = self.mode_le_mans_1024de40;
        self.track_number = 7;
        self.day_hour = 0xc4e0;
        self.weather = 0;
        self.players = 1;
        // `[+0x20e0c, +0x20e18, +0x20e14, +0x20e10]`: the 1.0 is `+0x20e18`.
        self.factors = [0.95, 1.0, 0.95, 0.95];
        if let Some([e0c, e10, e14]) = duration_factors(ticks, self.mode_le_mans) {
            self.factors = [e0c, 1.0, e14, e10];
        }
        self.fields = DoorFields {
            e44: ticks,
            e58: 0,
            e54: DURATION_24_H_IN_TICKS / ticks,
            c78: 0,
            c44: 0,
        };
    }

    /// Enter on *Qualify* of screens 16 and 40: the session type (`+0x209d8`) and the laps
    /// (`+0x20e48`). On 40 (`FUN_10051a30` case 0): 9 for Sprint, 10 for Endurance; on 16: 0xb.
    pub fn write_qualifying(&mut self, kind: u32, lap_three: bool) {
        self.session_kind = kind;
        self.qualifying_laps = if lap_three { 3 } else { 1 };
    }

    /// What `FUN_10021a70` writes: `+0x20c80` = number of cars, `+0x20c84` = the ids in ascending
    /// order, `+0x20d44` = the order, and the round's track, time, weather and factors.
    pub fn prepare_qualifying(&mut self, round: &Round, ids: &[u32], player: u32, region: u8) {
        // `0x10021ff9..0x10022006`: `+0x20e60 = 0x102106c0[round + career·12]` (o `DAT_006eae14`).
        self.rain_20e60 = round.e60;
        let n = ids.len().min(16);
        self.player_car = player;
        self.grid.car_number = n as u32;
        let mut sorted = [0u32; GRID_PLACES];
        sorted[..n].copy_from_slice(&ids[..n]);
        for i in 0..n {
            for j in i..n {
                if sorted[j] < sorted[i] {
                    sorted.swap(i, j);
                }
            }
        }
        self.grid.cars = sorted;
        let mut inverted = [0u32; GRID_PLACES];
        for k in 0..n {
            inverted[k] = ids[n - 1 - k];
        }
        if n >= 3 {
            if let Some(i) = inverted[..n].iter().position(|&c| c == player) {
                inverted.swap(n - 3, i);
            }
        }
        self.grid.start_order = inverted;
        if round.track != 0 {
            self.track_number = round.track;
            self.day_hour = round.hour;
            self.weather = u32::from(round.weather);
            self.fields.e44 = round.e44;
            self.fields.e58 = round.e58;
        }
        self.fields.e54 = 0;
        self.fields.c78 = 0;
        self.players = u32::from(region);
        if region == 0 {
            self.one_player = OnePlayer {
                e78: 1,
                e6c: 1,
                e68: 0.5,
            };
        }
    }

    /// Hour and minutes of the time of day.
    pub fn hour_and_minutes(&self) -> (u32, u32) {
        (self.day_hour / 3600, (self.day_hour % 3600) / 60)
    }
}

//
// 6. Input and requests to the host
//

/// What the update of a screen receives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// No key.
    Nothing,
    /// ↑ (or POV up).
    Top,
    /// ↓.
    Low,
    /// ← (changes the widgets).
    Left,
    /// →.
    Right,
    /// *Enter*.
    Confirm,
    /// Escape (back to the previous screen).
    Return,
}

/// What the state machine asks the host for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Play the menu sound with this id (`FUN_1002ce00`; the ids of the `.pck`).
    Sound(u16),
    /// Play this `.avi` (`FUN_10016a60`).
    Video(String),
    /// The screen changed (the host can restart the fade, `DAT_101e2998 = -1`).
    ChangedFromScreen(u8),
    /// Open the race gate (`+0x1c = 3`).
    OpenRace,
    /// *Load … Le Mans* of screen 28 (`FUN_1003eb20`): read `<current save>.lma` (0) or `.lmp` (1).
    /// The host answers with [`Menus::resumed_le_mans`].
    ResumeLeMans(u8),
    /// Quit the game (`+0x1c = -1`).
    Exit,
    /// The host should save (`WriteCareerSave`); the slot is up to the host.
    Save,
    /// The host should load (`LoadCareerSave`).
    Load,
    /// The save screen opened in this mode.
    SaveMenu(SaveMode),
    /// Save the career as `<name>.sav` (`WriteCareerSave` of screen 20). The host answers with
    /// [`Menus::saved`].
    SaveAs(String),
    /// Load the saved game with this name (`LoadCareerSave` of screen 20, mode 0); the host answers
    /// with [`Menus::loaded`].
    LoadNamed(String),
    /// Delete the saved game with this name (`FUN_10044750`: the `.sav`, then the `.lma` and the
    /// `.lmp`); the host answers with [`Menus::cleared`].
    EraseNamed(String),
    /// Screen 20 opened: the host reads the list of `*.sav` (`DrawSaveGameMenu`) and answers with
    /// [`Menus::set_games`].
    ReadGames,
    /// Read the header (`Save: <ctime>`) of `<name>.sav` (`ReadSaveHeader`); the host answers with
    /// [`Menus::set_header`].
    ReadGameHeader(String),
    /// Show the pop-up message `n` (see [`MESSAGES`]).
    Message(usize),
    /// Screen 22 opened: the host reads the replay folders (`lap\*.lap` or `race\*.rac`, and
    /// whether `replay.rac` exists) and answers with [`Menus::set_replays`].
    ReadReplays(ReplayMode),
    /// *Save Replay* (screen 22, mode 2): delete the replay `replace` (the existing name, with its
    /// case on disk) and move `replay.rac` to the chosen name.
    KeepReplay {
        /// The chosen name (without extension).
        name: String,
        /// The replay of the list with the same name (`__strcmpi`), to delete first.
        replace: Option<String>,
    },
    /// *View Lap/Race Replay* (screen 22, modes 0/1; `FUN_1003f8f0`): the host should read the file
    /// header and start the race in playback.
    SeeReplay {
        /// `true` = race replay (`.rac`), `false` = lap replay (`.lap`).
        race: bool,
        /// The file name with its extension (`<name>.rac` / `<name>.lap`).
        file: String,
    },
}

/// The mode of screen 22 (`DAT_101e2cf0`): view lap replays, view race replays or save the last
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReplayMode {
    /// 0 — *View Lap Replay* (`..\data\replays\lap\*.lap`).
    #[default]
    Lap,
    /// 1 — *View Race Replay* (`..\data\replays\race\*.rac`).
    Race,
    /// 2 — *Save Replay*.
    Keep,
}

/// The mode of screens 20/46 (`DAT_101eca60`): load, save or delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveMode {
    /// Load a game.
    Load,
    /// Save (also asked when quitting, `ProcessConfirmBox`, action code 6).
    Save,
    /// Delete.
    Erase,
}

/// The confirmation box (`ProcessConfirmBox`, `0x1001c0e0`), used by every question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Box {
    /// What "Yes" does.
    pub action: BoxAction,
    /// `DAT_101e2e1c`: `false` = "No" is highlighted (the original's default).
    pub affirmative: bool,
    /// `DAT_101e2e18`: the second window (*Save Game Before Quitting?*).
    pub second: bool,
}

/// The angle of the box sliding in (`_DAT_101e296c`): `ProcessConfirmBox` adds `π / fps` per frame
/// up to `π/2` and draws everything shifted by it.
pub fn box_slip_step(angle: f32, dt_ms: u32) -> (i32, f32) {
    let fps = 1000.0 / (dt_ms as f32 + 1.0);
    let angle = (angle + std::f32::consts::PI / fps).min(std::f32::consts::FRAC_PI_2);
    (320 - (angle.sin() as f64 * 320.0) as i32, angle)
}

/// What the confirmation box decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxAction {
    /// "Quit Game - Are You Sure?" (`DAT_101e2e18 == 0`, action code 0).
    ExitFromGame,
    /// "Save Game Before Quitting?" (action code 6 → opens screen 20).
    SaveBeforeOfExit,
    /// *Delete Game - Are You Sure?* (`ProcessConfirmBox` type 4, screen 20 in mode 3).
    Erase,
    /// *Overwrite Unsaved Data?* (`ProcessConfirmBox` type 3, *New Game* of screen 46).
    NewGame,
    /// "Sign for Team - Are You Sure?" (`DrawSignForTeamConfirm`, `0x1004e790`).
    SignTeam,
    /// "Overwrite - Are You Sure?" (screen 20 saving over a game; action code 7).
    Overwrite,
    /// "Skip to Next Season?" (`FUN_1004e9f0`, `DAT_101e2ea0`): *Continue* of a class 8 e-mail with
    /// a promised team. *Yes* takes the promised team and starts the next season.
    SkipSeason,
}

impl Box {
    /// The "Skip to Next Season?" box. `FUN_1004e9f0` sets no default: it keeps what `DAT_101e2e9c`
    /// had.
    pub fn skip_season() -> Self {
        Box {
            action: BoxAction::SkipSeason,
            affirmative: false,
            second: false,
        }
    }

    /// The quit box. `UpdateMainMenu` (screen 0) opens it with "No" highlighted (`DAT_101e2e1c =
    /// 0`); `FUN_10043200` (screen 6) keeps the last highlight.
    pub fn output(affirmative: bool) -> Self {
        Box {
            action: BoxAction::ExitFromGame,
            affirmative,
            second: false,
        }
    }

    /// The "sign for team" box, with the same Yes/No words and the same default ("No").
    pub fn sign() -> Self {
        Box {
            action: BoxAction::SignTeam,
            affirmative: false,
            second: false,
        }
    }
}

//
// 7. The Championship (career state + calendar)
//

/// A round of the calendar (`lmcds.dat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Round {
    /// The track number of the round (`+0x00`, → `+0x20c7c`).
    pub track: u32,
    /// The time of day of the round (`+0x04`, → `+0x20e50`).
    pub hour: u32,
    /// The weather (`+0x10`, `char` → `+0x20e4c`).
    pub weather: u8,
    /// The raw time of day of the round (`DAT_1022eb64[round]` in Sprint, `DAT_1023e4ec[round]` in
    /// Endurance, 0..=3), drawn at the new season ([`round_day_time`]).
    pub day_time: u8,
    /// `+0x20e60` of the round (table `0x102106c0[round + career·12]`, read by `FUN_1001c7e0` at
    /// the end of `lmcds.dat`).
    pub e60: u32,
    /// `+0x20e18` of the round (table `0x102108a0[round + career·12]`, a `float` − 83.0 in the
    /// file).
    pub e18: u32,
    /// The three weather probabilities (`+0x11`, `+0x12`, `+0x13`; 0..100).
    pub p11: u8,
    pub p12: u8,
    pub p13: u8,
    /// `+0x15` (`char` → `+0x20e44`, the duration) and `+0x08` (→ `+0x20e58`), as `FUN_10021a70`
    /// copies them.
    pub e44: u32,
    pub e54: u32,
    pub e58: u32,
}

impl Default for Round {
    fn default() -> Self {
        Self {
            track: 0,
            hour: 0,
            weather: 0,
            day_time: 0,
            e60: 0,
            e18: 0,
            p11: 0,
            p12: 0,
            p13: 0,
            e44: 0,
            e54: 0,
            e58: 0,
        }
    }
}

/// The weather (0..3) of a round from a draw of `0..100` and the three probabilities
/// (`FUN_100201c0`).
pub fn round_weather(draw: u8, p11: u8, p12: u8, p13: u8) -> u8 {
    let r = u32::from(draw);
    let (a, b, c) = (u32::from(p11), u32::from(p12), u32::from(p13));
    if r < a {
        0
    } else if r < a + c {
        1
    } else if r < a + c + b {
        2
    } else {
        3
    }
}

/// The time of day of a round from a draw of `0..100` (`FUN_100201c0`): in Sprint `r < 5` → 1
/// (night), `r < 60` → 0, otherwise the later ones; Endurance has its own limits.
pub fn round_day_time(draw: u8, endurance: bool) -> u8 {
    let (night, zero, three) = if endurance { (15, 0x39, 0x4d) } else { (5, 0x3c, 0x4f) };
    if draw < night {
        1
    } else if draw < zero {
        0
    } else {
        u8::from(draw > three) + 2
    }
}

impl Round {
    /// The night of the round (time of day 1): the icon of screen 40.
    pub fn night(&self) -> bool {
        self.day_time == 1
    }
}

/// A season of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Season {
    /// The 10 rounds.
    pub rounds: [Round; 10],
}

impl Default for Season {
    fn default() -> Self {
        Self {
            rounds: [Round::default(); 10],
        }
    }
}

/// An e-mail (a record of a region of the `.sav`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Email {
    /// The class (`+0x00`): `0`/`6` = offer · `1/2/3/8` = continue · `4/9` = only back.
    pub class: u8,
    /// The team id (`+0x01`).
    pub team: u8,
    /// Whether it was read (`+0x02`).
    pub read: bool,
    /// The subject (`+0x4b4`, e.g. `GT2 Offer`).
    pub subject: String,
    /// The body split into lines (`+0x03` = how many, `+0x04` = lines of `0x96`), as it comes from
    /// the `.sav`. Empty in a new e-mail.
    pub body: Vec<String>,
    /// The letter drawn for a new e-mail (`FUN_10020640`: class 6 → `rand() % 7`, the index in the
    /// phrase table). `None` in those from the `.sav`.
    pub model: Option<u8>,
}

/// The two offers of a new season (end of `FUN_100201c0`: `FUN_10020640(6, 0x31)` and
/// `FUN_10020640(6, 0x2d)`).
pub const NEW_SEASON_OFFERS: [u8; 2] = [0x31, 0x2d];

/// The extra offers of a new season (`FUN_100201c0`, after the two above), one per flag of
/// [`Championship::extra_offers`] (`[e1c4, e1c8, e1cc]`).
pub const NEW_SEASON_EXTRA_OFFERS: [(u8, u8, u8); 3] = [(15, 0x51, 101), (13, 0x50, 103), (11, 0x14, 105)];

/// The letter of each class 10..15 (`0x10071f0c`).
pub const CHEAT_CAR_CARDS: [u8; 6] = [104, 105, 102, 103, 100, 101];

/// `PTR_s_Cheat_Car_10087378[language]`: the subject of the cheat car offers.
pub const CHEAT_SUBJECT_CAR_IN: [&str; 6] = [
    "Cheat Car",
    "Voiture Cachée",
    "Cheat-Wagen",
    "Coche trampa",
    "Auto Truccata",
    "Enganar Carro",
];

/// The subject of an offer of classes 10..15 (`FUN_10020640`): `<GT1|GT2|Prototype>` by team, `" "`
/// and [`CHEAT_SUBJECT_CAR_IN`].
pub fn cheat_car_subject_in(team: u8, language: u8) -> String {
    subject_with_class(team, language, &CHEAT_SUBJECT_CAR_IN)
}

/// The subject of an e-mail as `FUN_10020640` and `FUN_10023530` build it: the class label of
/// `team` (`< 0x1f` GT1, `< 0x3d` GT2, otherwise Prototype) and the text.
pub fn subject_with_class(team: u8, language: u8, texts: &[&str; 6]) -> String {
    let language = usize::from(language).min(5);
    let class = if team < 0x1f {
        "GT1"
    } else if team < 0x3d {
        "GT2"
    } else {
        PROTOTYPE_LABEL[language]
    };
    format!("{class} {}", texts[language])
}

/// The region of the 24 Hours inbox (`DAT_1023e514`: region 2 of block 2, `+0x24`).
pub const REGION_LE_MANS: u8 = 2;
/// The class of a 24 Hours offer (`UpdateMainMenu` → `FUN_10023530(7, team)`).
pub const CLASS_OFFER_LE_MANS: u8 = 7;
/// The class of *Welcome Aboard!* of the 24 Hours (`FUN_10055ee0` → `FUN_10023530(1, team)`).
pub const CLASS_BEM_COMING_LE_MANS: u8 = 1;
/// The position of each team (`0x1006ef7c`, 100 bytes; `0xff` = none). The draw of the 24 Hours
/// offers looks teams up by position.
pub const TEAM_POSITION: &[u8] = &[
    255, 7, 12, 0, 3, 10, 255, 255, 8, 4, 6, 9, 14, 5, 255, 255, 1, 2, 13, 11, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 33, 40, 255, 28, 34, 35, 32, 38, 39, 31, 36, 30, 255, 255,
    42, 255, 29, 37, 43, 41, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 20, 15, 18, 23, 21,
    22, 26, 27, 25, 16, 17, 19, 255, 24, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0,
];
/// The teams `FUN_10023530` accepts in an e-mail (`0x10093244` + `0x49/0x50/0x51/0x14`).
pub const EMAIL_TEAMS: [u8; 48] = [
    1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 16, 17, 18, 19, 31, 32, 34, 35, 36, 37, 38, 39, 40, 41,
    42, 45, 47, 48, 49, 50, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 74, 0x49, 0x50, 0x51,
    0x14,
];

/// The position of team `t` for the draw of the 24 Hours offers: byte `0x1006ef7c + t`. The draw
/// reads up to `t = 100`; bytes 99 and 100 are past the table.
fn position_in_draw(t: i32) -> i32 {
    match usize::try_from(t) {
        Ok(i) if i < TEAM_POSITION.len() => i32::from(TEAM_POSITION[i]),
        Ok(i) if i <= 100 => 0,
        _ => 0xff,
    }
}

/// How many e-mails the list shows at once (`DrawMailScreen`: `min(count, 6)`).
pub const VISIBLE_EMAILS: usize = 6;

/// The "Offer" subject in 6 languages (table `0x100872e8`), after the class label
/// ([`subject_with_class`]).
pub const OFFER_SUBJECT: [&str; 6] = ["Offer", "Offre", "Angebot", "Oferta", "Offerta", "Oferta"];

/// The *Welcome Aboard!* subject in 6 languages, after the class label.
pub const WELCOME_SUBJECT: [&str; 6] = [
    "Welcome Aboard!",
    "Bienvenue au Volant !",
    "Willkommen im Team!",
    "¡Bienvenido a bordo!",
    "Benvenuto Fra Noi!",
    "Bem vindo a Bordo!",
];

/// The *Warning!* text (class 2) in 6 languages (`PTR_s_Warning__10087318`).
pub const WARNING_SUBJECT: [&str; 6] = [
    "Warning!",
    "Attention !",
    "Achtung!",
    "¡Atención!",
    "Avvertimento!",
    "Aviso!",
];
/// The *Withdrawal* text (class 4) in 6 languages (`PTR_s_Withdrawal_10087330`).
pub const WITHDRAWAL_SUBJECT: [&str; 6] =
    ["Withdrawal", "Retrait", "Rücktritt", "Retirado", "Ritiro", "Abandono"];
/// The *Bye Bye!* text (classes 3 and 9) in 6 languages (`PTR_s_Bye_Bye__10087348`).
pub const BYE_SUBJECT_BYE: [&str; 6] = [
    "Bye Bye!",
    "Au Revoir !",
    "Und tschüß!",
    "¡Hasta luego!",
    "Licenziato!",
    "Até à vista!",
];
/// The letters of class 9 (`0x10071ef4[rand() % 6]`): offers of the next season withdrawn.
pub const CLASS_9_CARDS: [u8; 6] = [97, 98, 99, 107, 108, 109];

/// The offer subject in `language` (0..5).
pub fn offer_subject_in(team: u8, language: u8) -> String {
    subject_with_class(team, language, &OFFER_SUBJECT)
}

/// The label of the Prototype class by language (`PTR_s_Prototype_10086628[lang]`).
pub const PROTOTYPE_LABEL: [&str; 6] = [
    "Prototype",
    "Prototype",
    "Prototyp",
    "Prototipo",
    "Prototipi",
    "Protótipo",
];

/// The classes of the 3 extra offers of screen 35 (`FUN_100570d0`): `FUN_10023530(DAT_10071d4c,
/// 0x51)`, `(DAT_10071d44, 0x50)` if `e1c8`, and `(DAT_10071d3c, 0x14)` if `e1cc`.
pub const EXTRA_OFFERS: [(u8, u8); 3] = [(14, 0x51), (12, 0x50), (10, 0x14)];
/// How many offer letters (class 6) there are to draw: `FUN_10020640` uses `rand() % 7`.
pub const OFFER_CARDS: u8 = 7;
/// The screens whose drawing calls `FUN_10048220` (the global flash): 13, 9, mail (12), menu 0.
pub const fn global_flash_screen(screen: u8) -> bool {
    matches!(
        screen,
        CHAMPIONSHIP_SEASON | EMAIL_LIST | EMAIL | MAIN_MENU
    )
}
/// The sound of the code flash (`FUN_1002ce00(0xd, 0)`, `0x10047f05`).
pub const CODE_FLASH_SOUND: u16 = 0xd;
/// The letters class 0 draws (`0x10020a53`: `0x10071d6c[rand() % 0xe]`) = `7..=20`, the other
/// offers of the championship.
pub const CLASS_0_CARDS: [u8; 14] = [7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20];
/// How many characters fit in a line of the letter (`FUN_10020640`: `0x36 < col`).
pub const CARD_COLUMNS: usize = 0x37;
/// How many lines the letter stores (`+0x04`, 5 of `0x96`).
pub const CARD_LINES: usize = 5;

/// How many cars the grid of each class has (0, 1, 2): `16/13/15` (`0x1001eb0e..0x1001eb21`).
pub const CARS_PER_CLASS: [usize; 3] = [16, 13, 15];

/// The points of each championship place (`DAT_102099a0`, 16 dwords), written at start
/// (`0x1001e762..0x1001e79d`).
pub const POINTS_PER_PLACE: [u32; 16] = [10, 6, 4, 3, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// The average below which there is a warning (`DAT_1006e10c`, 44 bytes, one per tier).
pub const MEAN_NOTICE: [u8; 44] = [
    86, 86, 86, 86, 79, 71, 64, 57, 50, 43, 36, 29, 21, 14, 7, 86, 86, 86, 83, 75, 67, 58, 50, 42,
    33, 25, 17, 8, 86, 86, 86, 86, 79, 73, 66, 59, 53, 46, 40, 33, 26, 20, 13, 6,
];
/// The round (`round + 1`) from which there can be a warning (`DAT_1006e138`).
pub const ROUND_NOTICE: [u8; 44] = [
    4, 4, 4, 5, 5, 5, 5, 5, 5, 5, 5, 7, 7, 7, 7, 5, 5, 5, 5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 3, 3, 4, 4,
    4, 5, 5, 5, 5, 5, 7, 7, 7, 7, 7, 7,
];
/// The average below which the player is fired (`DAT_1006e164`).
pub const DISMISS_MEAN: [u8; 44] = [
    80, 80, 80, 80, 79, 71, 64, 57, 50, 43, 36, 29, 21, 14, 7, 83, 80, 80, 80, 75, 67, 58, 50, 42,
    33, 25, 17, 8, 83, 80, 80, 80, 79, 73, 66, 59, 53, 46, 40, 33, 26, 20, 13, 6,
];
/// The round from which the player can be fired (`DAT_1006e190`).
pub const DISMISS_ROUND: [u8; 44] = [
    6, 6, 6, 7, 7, 7, 7, 8, 8, 8, 8, 9, 9, 9, 9, 7, 7, 7, 8, 8, 8, 8, 8, 8, 9, 9, 19, 9, 7, 7, 8,
    8, 8, 8, 8, 8, 8, 8, 9, 9, 9, 9, 9, 9,
];

/// The four thresholds of a tier (see [`tier_thresholds`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    /// [`MEAN_NOTICE`].
    pub mean_notice: u8,
    /// [`ROUND_NOTICE`].
    pub round_notice: u8,
    /// [`DISMISS_MEAN`].
    pub dismiss_mean: u8,
    /// [`DISMISS_ROUND`].
    pub dismiss_round: u8,
}

/// The thresholds of the team's tier (`FUN_10022e20`): the tier is `DAT_1006e0e0[position]`, with
/// position `DAT_1006ef7c[team]` ([`TEAM_POSITION`]).
pub fn tier_thresholds(team: u8) -> Thresholds {
    let p = position_in_draw(i32::from(team));
    match usize::try_from(p) {
        Ok(e) if e < MEAN_NOTICE.len() => Thresholds {
            mean_notice: MEAN_NOTICE[e],
            round_notice: ROUND_NOTICE[e],
            dismiss_mean: DISMISS_MEAN[e],
            dismiss_round: DISMISS_ROUND[e],
        },
        _ => Thresholds {
            mean_notice: 255,
            round_notice: 255,
            dismiss_mean: 255,
            dismiss_round: 71,
        },
    }
}

/// The team's tier (`DAT_1006e0e0[DAT_1006ef7c[team]]`); teams without a position read `0x1006e0e0
/// + 0xff` = 255.
pub fn team_tier(team: u8) -> u8 {
    let p = position_in_draw(i32::from(team));
    if (0..44).contains(&p) {
        p as u8
    } else {
        255
    }
}

/// The conditions of offers and withdrawals (`0x1006e1bc..0x1006e9fc`, 44 rows × 16 triples `[tier,
/// average, c]`). Row `l` is the team at position `l`.
pub const OFFER_TRIPLOS: [[[u8; 3]; 16]; 44] = [
    [[0, 93, 92], [1, 100, 99], [2, 100, 99], [3, 100, 99], [4, 100, 99], [5, 100, 99], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[1, 93, 92], [2, 93, 92], [3, 93, 92], [4, 93, 92], [5, 93, 92], [6, 93, 92], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[2, 93, 92], [3, 86, 85], [4, 86, 85], [5, 86, 85], [6, 86, 85], [7, 86, 85], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[3, 86, 85], [4, 79, 78], [5, 79, 78], [6, 79, 78], [7, 79, 78], [8, 79, 78], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[4, 79, 78], [255, 255, 255], [5, 71, 70], [6, 71, 70], [7, 71, 70], [8, 71, 70], [9, 71, 70], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[5, 71, 70], [255, 255, 255], [6, 64, 63], [7, 64, 63], [8, 64, 63], [9, 64, 63], [10, 64, 63], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[6, 64, 63], [255, 255, 255], [7, 57, 56], [8, 57, 56], [9, 57, 56], [10, 57, 56], [11, 57, 56], [12, 57, 56], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[7, 57, 56], [255, 255, 255], [8, 50, 49], [9, 50, 49], [10, 50, 49], [11, 50, 49], [12, 50, 49], [13, 50, 49], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[8, 50, 49], [255, 255, 255], [9, 43, 42], [10, 43, 42], [11, 43, 42], [12, 43, 42], [14, 43, 42], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[9, 43, 42], [255, 255, 255], [10, 36, 35], [11, 36, 35], [12, 36, 35], [13, 36, 35], [14, 36, 35], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[10, 36, 35], [255, 255, 255], [11, 29, 28], [12, 29, 28], [13, 29, 28], [14, 29, 28], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[11, 29, 28], [255, 255, 255], [12, 21, 20], [13, 21, 20], [14, 21, 20], [17, 100, 99], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[12, 21, 20], [255, 255, 255], [15, 100, 99], [17, 100, 99], [19, 100, 99], [22, 100, 99], [24, 100, 99], [16, 100, 99], [9, 29, 28], [8, 36, 35], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[13, 14, 13], [255, 255, 255], [14, 7, 6], [16, 92, 91], [18, 92, 91], [20, 92, 91], [21, 92, 91], [23, 92, 91], [11, 21, 20], [10, 29, 28], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[14, 7, 6], [255, 255, 255], [15, 92, 91], [17, 92, 91], [22, 92, 91], [23, 83, 82], [24, 83, 82], [12, 14, 13], [11, 21, 20], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[15, 92, 91], [16, 92, 91], [18, 92, 91], [19, 92, 91], [21, 92, 91], [23, 92, 91], [24, 92, 91], [27, 92, 91], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[16, 92, 91], [17, 92, 91], [19, 92, 91], [20, 92, 91], [22, 92, 91], [25, 92, 91], [26, 92, 91], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[17, 92, 91], [18, 83, 82], [20, 83, 82], [21, 83, 82], [23, 83, 82], [24, 83, 82], [26, 83, 82], [27, 83, 82], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[18, 83, 82], [19, 75, 74], [21, 75, 74], [22, 75, 74], [24, 75, 74], [25, 75, 74], [27, 75, 74], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[19, 75, 74], [20, 67, 66], [22, 67, 66], [23, 67, 66], [25, 67, 66], [26, 67, 66], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[20, 67, 66], [255, 255, 255], [21, 58, 57], [23, 58, 57], [24, 58, 57], [26, 58, 57], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[21, 58, 57], [255, 255, 255], [22, 50, 49], [24, 50, 49], [25, 50, 49], [27, 50, 49], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[22, 50, 49], [255, 255, 255], [23, 42, 41], [24, 42, 41], [25, 42, 41], [26, 42, 41], [27, 42, 41], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[23, 42, 41], [255, 255, 255], [24, 33, 32], [25, 33, 32], [26, 33, 32], [27, 33, 32], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[24, 33, 33], [255, 255, 255], [25, 25, 24], [26, 25, 24], [27, 25, 24], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[25, 25, 24], [255, 255, 255], [33, 92, 91], [32, 92, 91], [31, 92, 91], [30, 92, 91], [29, 92, 91], [28, 92, 91], [27, 17, 16], [26, 17, 16], [24, 25, 24], [22, 33, 32], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[26, 17, 16], [38, 99, 98], [37, 99, 98], [36, 99, 98], [35, 92, 91], [34, 92, 91], [27, 8, 7], [25, 17, 16], [23, 25, 24], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[27, 8, 8], [255, 255, 255], [43, 99, 98], [42, 99, 98], [41, 99, 98], [40, 92, 91], [39, 92, 91], [26, 8, 7], [25, 17, 16], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[28, 99, 98], [255, 255, 255], [42, 92, 91], [39, 92, 91], [36, 92, 91], [33, 92, 91], [30, 92, 91], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[29, 99, 98], [255, 255, 255], [43, 92, 91], [40, 92, 91], [37, 92, 91], [34, 92, 91], [31, 92, 91], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[30, 92, 91], [255, 255, 255], [41, 86, 85], [38, 86, 85], [35, 86, 85], [32, 86, 85], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[31, 86, 85], [255, 255, 255], [42, 79, 78], [39, 79, 78], [36, 79, 78], [33, 79, 78], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[32, 79, 78], [255, 255, 255], [43, 73, 72], [41, 73, 72], [39, 73, 72], [38, 73, 72], [35, 73, 72], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[33, 73, 72], [33, 80, 79], [42, 66, 65], [41, 66, 65], [39, 66, 65], [36, 66, 65], [34, 66, 65], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[34, 66, 65], [34, 73, 72], [43, 59, 58], [40, 59, 58], [37, 59, 58], [36, 59, 58], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[35, 59, 58], [35, 66, 65], [43, 53, 52], [41, 53, 52], [39, 53, 52], [38, 53, 52], [36, 53, 52], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[36, 53, 52], [36, 60, 59], [43, 46, 45], [42, 46, 45], [41, 46, 45], [40, 46, 45], [37, 46, 45], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[37, 46, 45], [37, 53, 52], [43, 40, 39], [42, 40, 39], [41, 40, 39], [40, 40, 39], [39, 40, 39], [38, 40, 39], [36, 46, 45], [34, 53, 52], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[38, 40, 39], [38, 47, 46], [43, 33, 32], [42, 33, 32], [41, 33, 32], [40, 33, 32], [39, 33, 32], [37, 40, 39], [35, 46, 45], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[39, 33, 32], [39, 40, 39], [43, 26, 25], [42, 26, 25], [41, 26, 25], [40, 26, 25], [37, 40, 39], [35, 46, 45], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[40, 26, 25], [40, 33, 32], [43, 20, 19], [42, 20, 19], [41, 20, 19], [39, 26, 25], [37, 40, 39], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[41, 20, 19], [41, 26, 25], [43, 13, 12], [42, 13, 12], [39, 26, 25], [38, 33, 32], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[42, 13, 12], [42, 20, 19], [43, 7, 6], [41, 13, 12], [40, 20, 19], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
    [[43, 7, 6], [43, 13, 12], [42, 13, 12], [41, 7, 6], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255], [255, 255, 255]],
];
/// The round (`round + 1`) from which each triple offers (`0x1006e9fc..0x1006ecbc`).
pub const OFFER_ROUND: [[u8; 16]; 44] = [
    [4, 7, 8, 8, 9, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [4, 7, 8, 8, 9, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [4, 7, 7, 8, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 7, 7, 8, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 6, 7, 8, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 6, 7, 8, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 6, 7, 8, 8, 9, 9, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 6, 6, 7, 7, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 7, 7, 8, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 6, 7, 7, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 6, 7, 8, 8, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 5, 6, 7, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 8, 8, 8, 8, 9, 9, 5, 5, 255, 255, 255, 255, 255, 255],
    [5, 255, 6, 7, 8, 8, 8, 9, 5, 5, 255, 255, 255, 255, 255, 255],
    [5, 255, 6, 7, 7, 8, 9, 5, 5, 255, 255, 255, 255, 255, 255, 255],
    [5, 6, 7, 7, 7, 8, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 5, 6, 6, 7, 8, 8, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 5, 6, 7, 7, 8, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 5, 6, 7, 7, 8, 8, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 5, 6, 7, 7, 8, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 255, 5, 5, 6, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 255, 5, 6, 6, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 255, 5, 6, 7, 7, 8, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 255, 5, 6, 7, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 255, 5, 6, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 255, 9, 9, 9, 8, 8, 7, 7, 6, 5, 5, 255, 255, 255, 255],
    [6, 9, 9, 9, 8, 8, 6, 5, 5, 255, 255, 255, 255, 255, 255, 255],
    [6, 255, 9, 9, 9, 8, 8, 5, 5, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 9, 8, 8, 8, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 9, 9, 8, 8, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 255, 9, 9, 8, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 255, 9, 9, 8, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 255, 9, 8, 8, 7, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 3, 9, 9, 8, 7, 6, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 3, 9, 8, 7, 6, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 3, 8, 8, 8, 7, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 3, 8, 8, 8, 7, 7, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [6, 3, 8, 8, 7, 7, 7, 6, 5, 5, 255, 255, 255, 255, 255, 255],
    [5, 3, 8, 7, 7, 6, 5, 5, 5, 255, 255, 255, 255, 255, 255, 255],
    [5, 3, 7, 7, 6, 5, 5, 6, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 3, 7, 7, 6, 5, 5, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 3, 6, 7, 5, 5, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 3, 6, 5, 5, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [5, 3, 3, 3, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
];
/// The round (`round + 1`) from which each triple withdraws (`0x1006ecbc..0x1006ef7c`).
pub const REMOVED_ROUND: [[u8; 16]; 44] = [
    [7, 10, 10, 10, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 10, 10, 9, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 10, 9, 9, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 10, 9, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 255, 8, 9, 9, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 255, 7, 8, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [7, 255, 8, 8, 10, 9, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 8, 7, 9, 8, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 9, 8, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 8, 9, 8, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 8, 9, 10, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 7, 8, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 10, 9, 10, 9, 10, 10, 8, 9, 255, 255, 255, 255, 255, 255],
    [8, 255, 8, 9, 10, 10, 10, 10, 8, 9, 255, 255, 255, 255, 255, 255],
    [8, 255, 9, 9, 8, 9, 10, 8, 9, 255, 255, 255, 255, 255, 255, 255],
    [8, 9, 10, 9, 8, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 8, 9, 8, 9, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 8, 9, 10, 9, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 9, 9, 10, 9, 10, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 9, 9, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 255, 9, 7, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 8, 9, 8, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 7, 9, 10, 8, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 9, 9, 10, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 255, 9, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 255, 10, 10, 10, 10, 10, 10, 10, 9, 8, 9, 255, 255, 255, 255],
    [9, 10, 10, 10, 10, 10, 9, 8, 9, 255, 255, 255, 255, 255, 255, 255],
    [9, 255, 10, 10, 10, 10, 10, 8, 9, 255, 255, 255, 255, 255, 255, 255],
    [9, 255, 10, 10, 10, 10, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 255, 10, 10, 10, 10, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 10, 10, 10, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 10, 10, 10, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 255, 10, 10, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 6, 10, 10, 10, 9, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 6, 10, 10, 9, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 6, 9, 10, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 6, 9, 9, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 6, 10, 10, 9, 10, 10, 9, 8, 9, 255, 255, 255, 255, 255, 255],
    [9, 7, 10, 9, 10, 9, 9, 8, 9, 255, 255, 255, 255, 255, 255, 255],
    [9, 7, 10, 9, 9, 9, 8, 10, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 7, 10, 10, 9, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 7, 9, 10, 9, 10, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [9, 7, 10, 9, 9, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
    [8, 5, 8, 8, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
];

/// The body of a letter from the phrase `model` (`FUN_10020640`): `#` is the name of `team`, `^`
/// the player's name and `%` the team's class (`GT1`/`GT2`/Prototype); split into lines.
pub fn card_body(
    model: &str,
    team_name: &str,
    player: &str,
    team: u8,
) -> Vec<String> {
    let class = if team < 0x1f {
        "GT1"
    } else if team < 0x3d {
        "GT2"
    } else {
        "Prototype"
    };
    let mut text = String::new();
    for c in model.chars() {
        match c {
            '#' => text.push_str(team_name),
            '^' => text.push_str(player),
            '%' => text.push_str(class),
            _ => text.push(c),
        }
    }
    let b: Vec<char> = text.chars().collect();
    let mut lines: Vec<Vec<char>> = vec![Vec::new()];
    let mut i = 0;
    while i < b.len() {
        if lines.last().map_or(0, Vec::len) >= CARD_COLUMNS {
            let line = lines.last_mut().expect("there is always a line");
            while i > 0 && b[i] != ' ' && line.pop().is_some() {
                i -= 1;
            }
            if lines.len() == CARD_LINES {
                break;
            }
            lines.push(Vec::new());
        }
        lines.last_mut().expect("there is always a line").push(b[i]);
        i += 1;
    }
    lines
        .into_iter()
        .map(|l| l.into_iter().collect())
        .collect()
}

/// The classes `ApplyTeamSigning` also treats as an offer when there is no team yet (`0x10071d3c`:
/// 10..15).
pub const EXTRA_OFFER_CLASSES: std::ops::RangeInclusive<u8> = 10..=15;
/// The *Welcome Aboard!* letters of class 8 (`0x10071eec`: `[96, 106][rand & 1]`).
pub const CLASS_8_CARDS: [u8; 2] = [96, 106];

/// A career (a region of block 2, `DAT_1021f1e0 + r × 0xF988`): everything `FUN_100201c0` (*New*)
/// clears.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Career {
    /// The round number (trailer `+0x04`, `DAT_1022e9b0`).
    pub round: u8,
    /// The player's team id (trailer `+0x08`; Sprint `DAT_1022e9b4`, Endurance `DAT_1023e33c`; `0`
    /// = no team yet).
    pub player_team: u8,
    /// The team in *View Car* (trailer `+0x09`).
    pub view_team: u8,
    /// The e-mails of the region (the first at `+0x24`, records of `0x4f4`).
    pub emails: Vec<Email>,
    /// The selected e-mail (trailer `+0x01`).
    pub selected: usize,
    /// The first visible e-mail of the list (trailer `+0x03`).
    pub first_visible: usize,
    /// The standings (16 entries of the trailer `+0x0a`/`+0x114`).
    pub standings: Vec<Standing>,
    /// The points of each entry in each round (trailer `+0x22`, 16 × 10 bytes: `[input][round]`),
    /// written by [`Championship::score_race`].
    pub round_points: [[u8; championship_data::ROUNDS_PER_SEASON]; 16],
    /// `DAT_1022eb20` (trailer `+0x174`): the sum of the player's marks, `100 − i × 100 / (N − 1)`
    /// per race (`i` = the place). `FUN_10022e20` divides it by the rounds.
    pub note_sum: i32,
    /// Trailer `+0x178`/`+0x17c`/`+0x180` (in region 2 = `DAT_1024de34/38/3c`): the player's best
    /// class place in the 24 Hours (1 = first, 0 = none) and related values.
    pub best_place_in_class: [i32; 3],
    /// The promised team (trailer `+0x06` = flag, `+0x07` = id; `DAT_1022e9b2`/`b3`): the one the
    /// player gets at the end of the season if not champion.
    pub promised_team: Option<u8>,
    /// `DAT_1022eb30` (trailer `+0x184`): copied by `FUN_10021a70` and `FUN_100223f0` to `+0x20e5c`
    /// ([`Game::mode_le_mans`]).
    pub mode_eb30: u32,
}

/// The *Championship* state: the common fields and the careers. `Deref`/`DerefMut` give the active
/// career ([`Championship::career`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Championship {
    /// The player's name (`+0x00` of block 2).
    pub name: String,
    /// The active career (`+0x20`, `DAT_1021f200`): `0` = Sprint, `1` = Endurance.
    pub region: u8,
    /// The stage (`+0x21`, `DAT_1021f201`), common to the careers: `FUN_100201c0` writes it without
    /// a region index.
    pub stage: u8,
    /// The careers: `[0]` Sprint, `[1]` Endurance and `[2]` the 24 Hours inbox
    /// ([`REGION_LE_MANS`]).
    pub careers: [Career; 3],
    /// The calendar: the 2 seasons (Sprint and Endurance) of `lmcds.dat`.
    pub seasons: [Season; 2],
    /// The 18 completed stages (the markers of screen 21): byte `+0x1d` of each record of the tail
    /// of block 2 (`0x1024de9c + k×0x28`).
    pub done_stages: [bool; STAGES],
    /// The open stages: byte `+0x00` of the same record (`FUN_1001f460` opens the first 12). Screen
    /// 21 hides closed cups 12..17.
    pub open_stages: [bool; STAGES],
    /// The 3 flags of extra offers at the end of the tail (`DAT_1024e1c4/c8/cc`): screen 35 uses
    /// all three, 34 the third and 29 the second.
    pub extra_offers: [bool; 3],
    /// **The player's saved tuning** (`tail+0x320/324/328/334` = `DAT_1024e198/19c/1a0/1ac`): the
    /// raw `u32` of the tyres, the fuel (`f32`), the downforce and the steering. `FUN_1001c720`
    /// copies them from the live state (`+0x20e64/68/6c/78`) at the start of each race opened from
    /// the menus ([`Game::player_tuning`]); `FUN_100186d0` writes them from the `lemans.ini` it
    /// read; they start at 0. The `.sav` stores them and loading restores them, but the game never
    /// uses them again (`FUN_1001c770` only copies them back on the return from the race, after
    /// `FUN_1001c720` has written them). *New Game* (`FUN_1001c7e0`) does not touch them.
    pub saved_tuning: [u32; 4],
    /// The unlocked cars of each stage: bytes `+0x01..+0x0A` of the same record (`0` = empty). The
    /// list of screen 11 joins those of the open stages ([`arcade_cars`]).
    pub unlocked_cars: [[u8; CARS_PER_STAGE]; STAGES],
    /// The race index of each cup (`0x1024dead + cup×0x28` = byte `+0x11` of the record), written
    /// by screens 25 and 24 and by the cup gate.
    pub cup_race: [u8; STAGES],
    /// The bytes of the races done in each cup (`0x1024deae + cup×0x28 + i` = `+0x12..`): `0` = to
    /// do, `1` = won, `≥ 2` = the place.
    pub done_races: [[u8; RACES_PER_CUP]; STAGES],
    /// The "won" flag of each race (`0x1024deba + cup×0x28 + i`): written together with the byte
    /// `1` on a victory and never cleared by a worse result.
    pub cup_victory: [[bool; RACES_PER_CUP]; STAGES],
    /// The language of new subjects (`DAT_1024f0c0`, 0..5): copied from [`Options::language`] by
    /// [`Menus`]; not stored in the `.sav`.
    pub language: u8,
}

/// Where [`Championship::saved_tuning`] is inside the tail of block 2: tyres, fuel, downforce and
/// steering (`DAT_1024e198/19c/1a0/1ac − 0x1024de78`).
const TAIL_TUNING: [usize; 4] = [0x320, 0x324, 0x328, 0x334];

/// How many stages the tail of the `.sav` has (`FUN_1001f460`: 12 open + 6 closed).
pub const STAGES: usize = 18;
/// Where the first stage record starts, inside the tail of block 2 (`0x2ECBC − 0x2EC98`).
const RECORD_STAGE: usize = 0x24;
/// The stride between stage records.
const STEP_STAGE: usize = 0x28;
/// The "stage done" byte inside the record.
const DONE_STAGE: usize = 0x1d;
/// The "race index" byte inside the record (`0x1024dead - 0x1024de9c`).
const RACE_INDEX_STAGE: usize = 0x11;
/// The bytes of the races done (`0x1024deae - 0x1024de9c`), `RACES_PER_CUP` in a row.
const STAGE_DONE_RACES: usize = 0x12;
/// The bytes of the "won" flag (`0x1024deba - 0x1024de9c` = `+0x1E`), one per race.
const VICTORY_STAGE: usize = 0x1e;
/// How many unlocked cars fit in the record (`+0x01..+0x0A`).
pub const CARS_PER_STAGE: usize = 10;
/// How many stages the initial state opens (`FUN_1001f460`: 0..11).
pub const OPEN_STAGES_IN_START: usize = 12;

/// The car list of screen 11 (`FUN_1003b310`): the unlocked cars of every open stage, without
/// repeats, in ascending number.
pub fn arcade_car_list(c: &Championship, cup_cars: &[Vec<u32>]) -> Vec<u32> {
    let mut list: Vec<u32> = (0..STAGES)
        .filter(|&k| c.open_stages[k])
        .flat_map(|k| {
            let n = cup_cars
                .get(k)
                .map_or(CARS_PER_STAGE, Vec::len)
                .min(CARS_PER_STAGE);
            c.unlocked_cars[k][..n]
                .iter()
                .filter(|&&b| b != 0)
                .map(|&b| b as u32)
                .collect::<Vec<_>>()
        })
        .collect();
    list.sort_unstable();
    list.dedup();
    list
}

/// The weather of each round in the career trailer (`DAT_1022eb34`, 10 dwords from `+0x188`),
/// written by `FUN_100201c0` and read by `FUN_10021a70`.
pub const ROUND_SAV_WEATHER: usize = 0x188;
/// The time of day of each round in block 2 of the `.sav` (10 dwords): Sprint at `DAT_1022eb64`
/// (`0xF984`) and Endurance at `DAT_1023e4ec`.
pub const DAY_SAV_TIME: [usize; 2] = [0xF984, 0x1F30C];

impl Default for Championship {
    fn default() -> Self {
        Self {
            name: String::new(),
            region: 0,
            stage: 0,
            careers: [
                Career::default(),
                Career::default(),
                Career::default(),
            ],
            seasons: [Season::default(); 2],
            cup_race: [0; STAGES],
            done_races: [[0; RACES_PER_CUP]; STAGES],
            cup_victory: [[false; RACES_PER_CUP]; STAGES],
            done_stages: [false; STAGES],
            open_stages: [false; STAGES],
            extra_offers: [false; 3],
            saved_tuning: [0; 4],
            unlocked_cars: [[0; CARS_PER_STAGE]; STAGES],
            language: 0,
        }
    }
}

impl std::ops::Deref for Championship {
    type Target = Career;
    fn deref(&self) -> &Career {
        self.career()
    }
}

impl std::ops::DerefMut for Championship {
    fn deref_mut(&mut self) -> &mut Career {
        self.mut_career()
    }
}

impl Championship {
    /// The active career (that of `region`).
    pub fn career(&self) -> &Career {
        &self.careers[(self.region as usize).min(2)]
    }

    /// The active career, mutable.
    pub fn mut_career(&mut self) -> &mut Career {
        &mut self.careers[(self.region as usize).min(2)]
    }

    /// The effect on the championship of one of the 15 codes of screen 45 (`FUN_10040750`), applied
    /// after 1 s.
    pub fn code_effect(&mut self, code: &str, rand: &mut crate::attract_24h::CrtRand) {
        let teams = || {
            EMAIL_TEAMS[..44]
                .iter()
                .copied()
                .filter(|&t| t != 0x2c)
                .collect::<Vec<u8>>()
        };
        match code.to_ascii_lowercase().as_str() {
            "alltracksplease" => self.open_stages[OPEN_STAGES_IN_START..].fill(true),
            // Real writing order (0x10041415..21): e1cc, e1c8, e1c4 (indices 2, 1, 0).
            "1999cheatcars" => {
                for i in [2, 1, 0] {
                    self.extra_offers[i] = true;
                }
            }
            "lemansoffers" => {
                let active = self.region;
                self.region = REGION_LE_MANS;
                self.emails.clear();
                self.selected = 0;
                for t in teams() {
                    self.put_email(CLASS_OFFER_LE_MANS, t, rand);
                }
                self.region = active;
            }
            "deboralm" => {
                let active = self.region;
                self.region = REGION_LE_MANS;
                self.put_email(CLASS_OFFER_LE_MANS, 0x49, rand);
                self.region = active;
            }
            "endoffers" => {
                self.region = 1;
                let k = &mut self.careers[1];
                k.emails.clear();
                k.selected = 0;
                for t in teams() {
                    self.put_career_email(0, t, rand);
                }
            }
            _ => {}
        }
    }

    /// A log line (on entering screen 42).
    pub fn summary(&self) -> String {
        let [s, e, _] = &self.careers;
        format!(
            "championship: sprint team {} round {} | endurance team {} round {} | active {}",
            s.player_team, s.round, e.player_team, e.round, self.region
        )
    }

    /// Reads the state from an open `.sav` (block 2 is the state): regions 0 and 1 (the two
    /// careers); the active one is `region_index()` (`+0x20`).
    pub fn from_sav(sav: &SavFile) -> Self {
        let mut c = Championship {
            name: sav.player_name(),
            region: sav.region_index(),
            stage: sav.stage(),
            ..Championship::default()
        };
        for (r, k) in c.careers.iter_mut().enumerate() {
            let Some(reg) = sav.region(r) else { continue };
            k.round = reg.round();
            k.player_team = reg.player_team();
            k.view_team = reg.view_team();
            k.selected = reg.selected() as usize;
            // `+0x03` (`DAT_1022e9af`, the list scroll): `UnpackCareerSave` does not touch it
            // (`FUN_10020640` only increments `+0x00`/`+0x02`), so the saved value stays.
            k.first_visible = usize::from(reg.trailer_byte(lm24_data::sav::TR_SCROLL));
            k.emails = reg
                .records()
                .iter()
                // As they are in the file; `Menus::loaded` rebuilds them afterwards
                // ([`Championship::rebuild_emails_from_sav`], the `UnpackCareerSave`).
                .map(|r| Email {
                    class: r.class(),
                    team: r.team_id(),
                    read: r.is_read(),
                    subject: r.subject(),
                    body: r
                        .body_lines()
                        .into_iter()
                        .take(r.line_count() as usize)
                        .collect(),
                    model: None,
                })
                .collect();
            k.standings = reg.standings();
            k.promised_team = (reg.trailer_byte(0x06) != 0).then(|| reg.trailer_byte(0x07));
            let t = reg.trailer_raw();
            k.mode_eb30 = u32::from_le_bytes([t[0x184], t[0x185], t[0x186], t[0x187]]);
            k.note_sum = i32::from_le_bytes([t[0x174], t[0x175], t[0x176], t[0x177]]);
            for (j, v) in k.best_place_in_class.iter_mut().enumerate() {
                let o = 0x178 + j * 4;
                *v = i32::from_le_bytes([t[o], t[o + 1], t[o + 2], t[o + 3]]);
            }
            for (j, line) in k.round_points.iter_mut().enumerate() {
                let o = 0x22 + j * championship_data::ROUNDS_PER_SEASON;
                line.copy_from_slice(&t[o..o + championship_data::ROUNDS_PER_SEASON]);
            }
        }
        // The weather and time of day of the rounds of both careers. The rest of the calendar is in
        // `lmcds.dat`, not in the `.sav`: see [`Championship::with_calendar`].
        let st = sav.state();
        let u = |o: usize| st.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        for e in 0..2 {
            let weather = e * lm24_data::sav::REGION_STRIDE
                + lm24_data::sav::TRAILER_OFFSET
                + ROUND_SAV_WEATHER;
            for (r, round) in c.seasons[e].rounds.iter_mut().enumerate() {
                if let Some(v) = u(weather + r * 4) {
                    round.weather = v as u8;
                }
                if let Some(v) = u(DAY_SAV_TIME[e] + r * 4) {
                    round.day_time = v as u8;
                }
            }
        }
        let tail = sav.tail();
        if let Some(f) = lm24_data::saves_and_replays::tail_offer_flags(tail) {
            c.extra_offers = f.map(|v| v != 0);
        }
        for (i, &o) in TAIL_TUNING.iter().enumerate() {
            if let Some(b) = tail.get(o..o + 4) {
                c.saved_tuning[i] = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            }
        }
        for k in 0..STAGES {
            let o = RECORD_STAGE + k * STEP_STAGE;
            c.done_stages[k] = tail.get(o + DONE_STAGE).is_some_and(|&b| b != 0);
            c.open_stages[k] = tail.get(o).is_some_and(|&b| b != 0);
            for i in 0..CARS_PER_STAGE {
                c.unlocked_cars[k][i] = tail.get(o + 1 + i).copied().unwrap_or(0);
            }
            c.cup_race[k] = tail.get(o + RACE_INDEX_STAGE).copied().unwrap_or(0);
            for i in 0..RACES_PER_CUP {
                c.done_races[k][i] = tail
                    .get(o + STAGE_DONE_RACES + i)
                    .copied()
                    .unwrap_or(0);
                c.cup_victory[k][i] = tail.get(o + VICTORY_STAGE + i).is_some_and(|&b| b != 0);
            }
        }
        c
    }

    /// Joins the calendar of `lmcds.dat` to a championship read from a `.sav`, which only has the
    /// weather and the time of day of each round.
    pub fn join_calendar(&mut self, calendar: &[Season; 2]) {
        for (e, season) in self.seasons.iter_mut().enumerate() {
            for (r, round) in season.rounds.iter_mut().enumerate() {
                *round = Round {
                    weather: round.weather,
                    day_time: round.day_time,
                    ..calendar[e].rounds[r]
                };
            }
        }
    }

    /// The inverse of [`Championship::from_sav`] (`WriteCareerSave`, `0x100445c0`): the 192 640
    /// bytes of the `.sav`, with the given `header` (`BuildSaveHeader`) and the blocks rebuilt over
    /// the `base`.
    pub fn to_sav(
        &self,
        base: Option<&[u8]>,
        name: &str,
        header: &str,
        body: impl Fn(&Email) -> Vec<String>,
    ) -> Vec<u8> {
        use lm24_data::sav as f;
        let mut b = match base {
            Some(b) if b.len() == f::FILE_SIZE => b.to_vec(),
            _ => vec![0; f::FILE_SIZE],
        };
        fn text(b: &mut [u8], o: usize, max: usize, t: &str) {
            b[o..o + max].fill(0);
            let t = t.as_bytes();
            let n = t.len().min(max - 1);
            b[o..o + n].copy_from_slice(&t[..n]);
        }
        text(&mut b, 0, f::HEADER_SIZE, header);
        text(&mut b, f::HEADER_SIZE + f::STATE_SIZE, f::NAME_SIZE, name);
        let e = f::HEADER_SIZE;
        text(
            &mut b,
            e + f::PLAYER_NAME_OFFSET,
            f::PLAYER_NAME_MAX,
            &self.name,
        );
        b[e + f::REGION_INDEX_OFFSET] = self.region;
        b[e + f::STAGE_OFFSET] = self.stage;
        for (r, k) in self.careers.iter().enumerate() {
            let reg = e + r * f::REGION_STRIDE;
            let records = reg + f::RECORDS_OFFSET;
            b[records..reg + f::TRAILER_OFFSET].fill(0);
            for (i, m) in k.emails.iter().take(f::RECORD_CAPACITY).enumerate() {
                let o = records + i * f::RECORD_STRIDE;
                let lines = if m.body.is_empty() {
                    body(m)
                } else {
                    m.body.clone()
                };
                let n = lines.len().min(f::REC_BODY_LINES);
                b[o + f::REC_CLASS] = m.class;
                b[o + f::REC_TEAM_ID] = m.team;
                b[o + f::REC_READ] = m.read as u8;
                b[o + f::REC_LINES] = n as u8;
                for (j, l) in lines.iter().take(n).enumerate() {
                    text(
                        &mut b,
                        o + f::REC_BODY + j * f::REC_BODY_LINE_LEN,
                        f::REC_BODY_LINE_LEN,
                        l,
                    );
                }
                text(&mut b, o + f::REC_SUBJECT, f::REC_SUBJECT_LEN, &m.subject);
            }
            let t = reg + f::TRAILER_OFFSET;
            b[t + f::TR_COUNT] = k.emails.len().min(f::RECORD_CAPACITY) as u8;
            b[t + f::TR_SELECTED] = k.selected as u8;
            b[t + f::TR_SCROLL] = k.first_visible as u8;
            b[t + f::TR_ROUND] = k.round;
            b[t + f::TR_PLAYER_TEAM] = k.player_team;
            b[t + f::TR_VIEW_TEAM] = k.view_team;
            // `+0x06`/`+0x07` (`DAT_1022e9b2`/`b3`): the flag and the promised team.
            b[t + 0x06] = k.promised_team.is_some() as u8;
            if let Some(e) = k.promised_team {
                b[t + 0x07] = e;
            }
            b[t + 0x184..t + 0x188].copy_from_slice(&k.mode_eb30.to_le_bytes());
            for (j, v) in k.best_place_in_class.iter().enumerate() {
                let o = t + 0x178 + j * 4;
                b[o..o + 4].copy_from_slice(&v.to_le_bytes());
            }
            // `+0x174` (`DAT_1022eb20`) and `+0x22` (`[input][round]`): block 2 is the frontend
            // memory as it is.
            b[t + 0x174..t + 0x178].copy_from_slice(&k.note_sum.to_le_bytes());
            for (j, line) in k.round_points.iter().enumerate() {
                let o = t + 0x22 + j * championship_data::ROUNDS_PER_SEASON;
                b[o..o + championship_data::ROUNDS_PER_SEASON].copy_from_slice(line);
            }
            for i in 0..f::TR_STANDINGS_COUNT {
                let s = k.standings.get(i).copied().unwrap_or(Standing {
                    team_id: 0,
                    points: 0,
                });
                b[t + f::TR_STANDINGS_IDS + i] = s.team_id;
                let p = t + f::TR_STANDINGS_POINTS + i * 4;
                b[p..p + 4].copy_from_slice(&s.points.to_le_bytes());
            }
        }
        for (k, season) in self.seasons.iter().enumerate() {
            let weather = e + k * f::REGION_STRIDE + f::TRAILER_OFFSET + ROUND_SAV_WEATHER;
            for (r, round) in season.rounds.iter().enumerate() {
                let o = weather + r * 4;
                b[o..o + 4].copy_from_slice(&u32::from(round.weather).to_le_bytes());
                let o = e + DAY_SAV_TIME[k] + r * 4;
                b[o..o + 4].copy_from_slice(&u32::from(round.day_time).to_le_bytes());
            }
        }
        let tail = e + f::TAIL_OFFSET;
        for k in 0..STAGES {
            let o = tail + RECORD_STAGE + k * STEP_STAGE;
            b[o] = self.open_stages[k] as u8;
            b[o + 1..o + 1 + CARS_PER_STAGE].copy_from_slice(&self.unlocked_cars[k]);
            b[o + DONE_STAGE] = self.done_stages[k] as u8;
            b[o + RACE_INDEX_STAGE] = self.cup_race[k];
            b[o + STAGE_DONE_RACES..o + STAGE_DONE_RACES + RACES_PER_CUP]
                .copy_from_slice(&self.done_races[k]);
            for i in 0..RACES_PER_CUP {
                b[o + VICTORY_STAGE + i] = self.cup_victory[k][i] as u8;
            }
        }
        // The 3 extra offer flags (`DAT_1024e1c4/c8/cc`, dwords at the end of the tail): block 2
        // is the frontend memory as it is, so they go in the `.sav` the way `from_sav` reads them.
        use lm24_data::saves_and_replays::{TAIL_OFFER_FLAGS_OFFSET, TAIL_OFFER_FLAG_COUNT};
        for (i, &v) in self.extra_offers.iter().take(TAIL_OFFER_FLAG_COUNT).enumerate() {
            let o = tail + TAIL_OFFER_FLAGS_OFFSET + i * 4;
            b[o..o + 4].copy_from_slice(&u32::from(v).to_le_bytes());
        }
        // The saved tuning (`FUN_1001c720`): also memory of block 2.
        for (&o, v) in TAIL_TUNING.iter().zip(self.saved_tuning) {
            b[tail + o..tail + o + 4].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    /// The initial state of the cups (`FUN_1001f460`, at frontend start): stages 0..11 open and
    /// 12..17 closed, each with its first two cars unlocked.
    pub fn cup_initial_state(&mut self, cup_cars: &[Vec<u32>]) {
        for k in 0..STAGES {
            self.open_stages[k] = k < OPEN_STAGES_IN_START;
            self.unlocked_cars[k] = [0; CARS_PER_STAGE];
            for (i, &car) in cup_cars
                .get(k)
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .take(2)
                .enumerate()
            {
                self.unlocked_cars[k][i] = car as u8;
            }
        }
    }

    /// Reads the calendar of `lmcds.dat`: 2 blocks of `0xF4`; the rounds start at `+0x04` and have
    /// `0x18` bytes.
    pub fn read_calendar(path: impl AsRef<Path>) -> std::io::Result<[Season; 2]> {
        let data = std::fs::read(path)?;
        Ok(Self::byte_calendar(&data))
    }

    /// The calendar from the bytes of `lmcds.dat`.
    pub fn byte_calendar(data: &[u8]) -> [Season; 2] {
        let mut seasons = [Season::default(); 2];
        for (e, season) in seasons.iter_mut().enumerate() {
            let base = e * championship_data::CALENDAR_BLOCK;
            for (r, round) in season.rounds.iter_mut().enumerate() {
                let off = base + championship_data::ROUNDS + r * championship_data::ROUND_STEP;
                if off + championship_data::ROUND_STEP > data.len() {
                    break;
                }
                round.track = u32::from_le_bytes([
                    data[off],
                    data[off + 1],
                    data[off + 2],
                    data[off + 3],
                ]);
                round.hour = u32::from_le_bytes([
                    data[off + championship_data::ROUND_HOUR],
                    data[off + championship_data::ROUND_HOUR + 1],
                    data[off + championship_data::ROUND_HOUR + 2],
                    data[off + championship_data::ROUND_HOUR + 3],
                ]);
                round.weather = data[off + championship_data::ROUND_WEATHER];
                round.p11 = data[off + 0x11];
                round.p12 = data[off + 0x12];
                round.p13 = data[off + 0x13];
                round.e44 = u32::from(data[off + championship_data::ROUND_FIELD_15]);
                let u32_in = |o: usize| {
                    u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]])
                };
                round.e58 = u32_in(off + championship_data::ROUND_FIELD_08);
                round.e54 = u32_in(off + championship_data::ROUND_FIELD_0C);
                // The end of the file (`0x1001e9b5..0x1001eab8`): 2 × 12 records of 7 dwords; the
                // 7th goes to `0x102106c0`.
                let tail = data.len().saturating_sub(24 * 28);
                let o = tail + (e * 12 + r) * 28 + 6 * 4;
                if data.len() >= 24 * 28 && o + 4 <= data.len() {
                    round.e60 = u32_in(o).wrapping_sub(0x53);
                    // The 3rd dword (`0x102108a0`): `float` − 83.0.
                    round.e18 = (f32::from_bits(u32_in(o - 4 * 4)) - 83.0).to_bits();
                }
            }
        }
        seasons
    }

    /// The season of the current region.
    pub fn season(&self) -> &Season {
        &self.seasons[(self.region as usize).min(1)]
    }

    /// The current round.
    pub fn current_round(&self) -> Round {
        let r = (self.round as usize).min(championship_data::ROUNDS_PER_SEASON - 1);
        self.season().rounds[r]
    }

    /// Starts a new season in `region` (`FUN_100201c0`, called by *New* on screen 42): makes it the
    /// active one and clears only that career (inbox, round, team, points), draws the weather and
    /// time of day of the rounds and adds the two initial offers.
    pub fn new_season(&mut self, region: u8, rand: &mut crate::attract_24h::CrtRand) {
        self.region = region.min(1);
        self.stage = 0;
        // `FUN_100201c0` clears in the career `DAT_1021f200` only the trailer `+0x00..+0x08`, the
        // points and the marks.
        let k = self.mut_career();
        k.emails.clear();
        k.selected = 0;
        k.first_visible = 0;
        k.round = 0;
        k.promised_team = None;
        k.player_team = 0;
        k.note_sum = 0;
        for s in k.standings.iter_mut() {
            s.points = 0;
        }
        // `FUN_100201c0`: first the weather of both careers (`DAT_10210ba0`), then the time of day
        // (`DAT_1022eb64`…).
        let mut hundred = || (rand.rand() % 100) as u8;
        for season in self.seasons.iter_mut() {
            for r in season.rounds.iter_mut() {
                r.weather = round_weather(hundred(), r.p11, r.p12, r.p13);
            }
        }
        for (e, season) in self.seasons.iter_mut().enumerate() {
            for r in season.rounds.iter_mut() {
                r.day_time = round_day_time(hundred(), e == 1);
            }
        }
        let mut emails = Self::start_offers(self.language, rand);
        for (&on, &(class, team, card)) in
            self.extra_offers.iter().zip(NEW_SEASON_EXTRA_OFFERS.iter())
        {
            if on {
                let _ = rand.rand();
                emails.push(Email {
                    class,
                    team,
                    read: false,
                    subject: cheat_car_subject_in(team, self.language),
                    body: Vec::new(),
                    model: Some(card),
                });
            }
        }
        self.emails = emails;
    }

    /// The two class 6 offers at the end of `FUN_100201c0` (`FUN_10020640(6, 0x31)` and `(6,
    /// 0x2d)`).
    fn start_offers(language: u8, rand: &mut crate::attract_24h::CrtRand) -> Vec<Email> {
        NEW_SEASON_OFFERS
            .iter()
            .map(|&team| Email {
                class: 6,
                team,
                read: false,
                subject: offer_subject_in(team, language),
                body: Vec::new(),
                // `FUN_10020640` class 6: `rand() % 7` in table `0x10071da4` (0..6).
                model: Some((rand.rand() % u32::from(OFFER_CARDS)) as u8),
            })
            .collect()
    }

    /// The start of a new profile (`FUN_1001c7e0`, called by `frontend_init` `0x10019b87`, by *New
    /// Game* of 46 and by 36), after reading `lmcds.dat`: both careers start a new season, the cups
    /// get their initial state and the 24 Hours inbox is emptied.
    pub fn profile_start(&mut self, rand: &mut crate::attract_24h::CrtRand) {
        for region in 0..2 {
            self.new_season(region, rand);
        }
        self.region = 0;
        self.extra_offers = [false; 3];
    }

    /// Puts an e-mail in the active inbox (`FUN_10023530(class, team)`): only teams of
    /// [`EMAIL_TEAMS`], without repeating (class, team); class 1 empties the inbox first.
    pub fn put_email(&mut self, class: u8, team: u8, rand: &mut crate::attract_24h::CrtRand) {
        if !EMAIL_TEAMS.contains(&team)
            || self
                .emails
                .iter()
                .any(|e| e.class == class && e.team == team)
        {
            return;
        }
        if class == CLASS_BEM_COMING_LE_MANS {
            self.emails.clear();
        }
        let (subject, model) = if class == CLASS_BEM_COMING_LE_MANS {
            (
                subject_with_class(team, self.language, &WELCOME_SUBJECT),
                37 + (rand.rand() % 7) as u8,
            )
        } else if EXTRA_OFFER_CLASSES.contains(&class) {
            // The third branch of `FUN_10023530`: `<class> Cheat Car` and the letter
            // `0x10071f0c[rand() % 0x10071d54[i] + i]`.
            let _ = rand.rand();
            (
                cheat_car_subject_in(team, self.language),
                CHEAT_CAR_CARDS[usize::from(class - *EXTRA_OFFER_CLASSES.start())],
            )
        } else {
            (offer_subject_in(team, self.language), 21 + (rand.rand() % 16) as u8)
        };
        self.emails.push(Email {
            class,
            team,
            read: false,
            subject,
            body: Vec::new(),
            model: Some(model),
        });
    }

    /// Enters the 24 Hours (*Le Mans 24 Hours* of the main menu, `UpdateMainMenu` case 0,
    /// `0x10048290`): the inbox [`REGION_LE_MANS`] becomes active and empty, and receives offers
    /// from teams drawn by position, depending on the best results so far.
    pub fn open_le_mans(&mut self, rand: &mut crate::attract_24h::CrtRand) {
        let e = self.careers[1].player_team;
        self.region = REGION_LE_MANS;
        self.stage = 0x19;
        *self.mut_career() = Career::default();
        let e_char = i32::from(e as i8);
        if e_char < 1 || e == 0x31 || e == 0x2d {
            for t in NEW_SEASON_OFFERS {
                self.put_email(CLASS_OFFER_LE_MANS, t, rand);
            }
        } else {
            let pe = position_in_draw(e_char);
            let l: i32 = if matches!(e, 0x14 | 0x50 | 0x51) { 0x2b } else { 0x2c - pe };
            let r = (rand.rand() % 4) as i32;
            let mut n = l / (r + 1);
            if n >= 10 {
                n = 10;
            } else if n < 3 {
                n = 2;
            }
            let mut exited = false;
            for _ in 0..n {
                let u = loop {
                    let u = (rand.rand() as i32) % l + 1 + pe;
                    if u != 0xff {
                        break u;
                    }
                };
                let mut i = 0;
                let t = loop {
                    if i > 99 {
                        break i;
                    }
                    if position_in_draw(i + 1) == u {
                        break i + 1;
                    }
                    i += 1;
                };
                self.put_email(CLASS_OFFER_LE_MANS, t as u8, rand);
                if t == e_char {
                    exited = true;
                }
            }
            if !exited && e != 0 {
                self.put_email(CLASS_OFFER_LE_MANS, e, rand);
            }
        }
        let extra = self.extra_offers;
        for (on, (class, team)) in extra.into_iter().zip(EXTRA_OFFERS) {
            if on {
                self.put_email(class, team, rand);
            }
        }
    }

    /// Signs in the 24 Hours (*Yes* of *Sign for Team*, `FUN_10055ee0`): the team of the e-mail
    /// becomes the player's (`DAT_1024dcc4`) and the inbox only keeps *Welcome Aboard!*.
    pub fn sign_le_mans(&mut self, rand: &mut crate::attract_24h::CrtRand) {
        let Some(t) = self.current_email().map(|e| e.team) else {
            return;
        };
        self.player_team = t;
        self.put_email(CLASS_BEM_COMING_LE_MANS, t, rand);
        if let Some(e) = self.emails.first_mut() {
            e.read = true;
        }
        self.selected = 0;
        self.first_visible = 0;
        self.stage = Self::team_class(t);
    }

    /// The scroll of the list after moving the selection (`FUN_10056130`): goes up above the first
    /// visible and down past the 6th.
    pub fn hit_scroll(&mut self) {
        if self.selected < self.first_visible {
            self.first_visible = self.selected;
        }
        if self.emails.len() > VISIBLE_EMAILS
            && self.selected > self.first_visible + VISIBLE_EMAILS - 1
        {
            self.first_visible = self.selected + 1 - VISIBLE_EMAILS;
        }
    }

    /// The selected e-mail.
    pub fn current_email(&self) -> Option<&Email> {
        self.emails.get(self.selected)
    }

    /// The destination of an item of *New Season*/*Continue*: round > 0 → *Continue*.
    pub fn has_elapsing_season(&self) -> bool {
        self.round > 0
    }

    /// Puts an e-mail in the active career (`FUN_10020640(class, team)`): only teams of
    /// [`EMAIL_TEAMS`]; classes 1 and 8 first remove the offers and warnings from the inbox, and
    /// other classes have their own letters and limits.
    pub fn put_career_email(&mut self, class: u8, team: u8, rand: &mut crate::attract_24h::CrtRand) {
        if !EMAIL_TEAMS.contains(&team) {
            return;
        }
        let language = self.language;
        let k = self.mut_career();
        if class == 1 || class == 8 {
            k.emails.retain(|e| {
                !matches!(e.class, 0 | 1 | 4 | 6 | 8)
                    && !EXTRA_OFFER_CLASSES.contains(&e.class)
            });
        }
        if k.emails
            .iter()
            .any(|e| e.class == class && e.team == team)
        {
            return;
        }
        // Class 4 first removes the offer (class 0) of the same team; an offer does not repeat, so
        // there is at most one.
        if class == 4 {
            k.emails.retain(|e| !(e.class == 0 && e.team == team));
        }
        let text = |t: &[&str; 6]| subject_with_class(team, language, t);
        let (subject, model) = match class {
            0 => (
                offer_subject_in(team, language),
                CLASS_0_CARDS[(rand.rand() % 14) as usize],
            ),
            1 => (text(&WELCOME_SUBJECT), 37 + (rand.rand() % 7) as u8),
            // `0x10071e1c[rand % 14]` = 44..57.
            2 => (text(&WARNING_SUBJECT), 44 + (rand.rand() % 14) as u8),
            // `0x10071e74[rand % 14]` = 66..79.
            3 => (text(&BYE_SUBJECT_BYE), 66 + (rand.rand() % 14) as u8),
            // `0x10071e54[rand & 7]` = 58..65.
            4 => (text(&WITHDRAWAL_SUBJECT), 58 + (rand.rand() & 7) as u8),
            8 => (text(&WELCOME_SUBJECT), CLASS_8_CARDS[(rand.rand() % 2) as usize]),
            9 => (text(&BYE_SUBJECT_BYE), CLASS_9_CARDS[(rand.rand() % 6) as usize]),
            // The last branch: `0x10071f0c[rand() % 0x10071d54[i] + i]`, `i` = the position of the
            // class in the table `0x10071d3c` (10..15); the counts are all 1, the letter is fixed.
            c if EXTRA_OFFER_CLASSES.contains(&c) => {
                let _ = rand.rand();
                (cheat_car_subject_in(team, language), CHEAT_CAR_CARDS[usize::from(c - 10)])
            }
            // Class 6: `0x10071da4[rand() % 7]` = 0..6, subject *Offer*.
            6 => (offer_subject_in(team, language), (rand.rand() % u32::from(OFFER_CARDS)) as u8),
            // The classes outside the switch (5, 7, 16..) fall into the last branch with `i = 6`
            // (the class is not in `0x10071d3c`): `0x10071f0c[rand() % 0x10071d54[6] + 6]`, with
            // `0x10071d54[6]` = 7 and dwords 6..12 of `0x10071f0c` all 0: letter 0.
            _ => {
                let _ = rand.rand();
                (cheat_car_subject_in(team, language), 0)
            }
        };
        k.emails.push(Email {
            class,
            team,
            read: false,
            subject,
            body: Vec::new(),
            model: Some(model),
        });
    }

    /// **Rebuilds the inboxes read from the `.sav`** (`UnpackCareerSave`, `0x100466b0`, called by
    /// `LoadCareerSave` after reading the file):
    ///
    /// - Sprint and Endurance (`DAT_1021f200` 0 and 1): keeps the read flags (`+0x02`) by position,
    ///   sets the count to 0, adds each e-mail again in order with `FUN_10020640(class, team)`
    ///   ([`Championship::put_career_email`]: a new letter is drawn, classes 1/8 remove the offers
    ///   already added, repeats and teams outside the list are left out) and puts the flags back by
    ///   position in the new inbox (not by e-mail);
    /// - 24 Hours: sets the count (`DAT_1024dcbc`) to 0 and adds each e-mail again with
    ///   `FUN_10023530` ([`Championship::put_email`]); here the read flags are not restored.
    ///
    /// The active career stays the same. Spends the CRT `rand()` of `frontend.dll` (one per e-mail
    /// added).
    pub fn rebuild_emails_from_sav(&mut self, rand: &mut crate::attract_24h::CrtRand) {
        let active = self.region;
        for region in 0..REGION_LE_MANS {
            self.region = region;
            let old = std::mem::take(&mut self.mut_career().emails);
            for e in &old {
                self.put_career_email(e.class, e.team, rand);
            }
            for (new, old) in self.mut_career().emails.iter_mut().zip(&old) {
                new.read = old.read;
            }
        }
        self.region = REGION_LE_MANS;
        let old = std::mem::take(&mut self.mut_career().emails);
        for e in &old {
            self.put_email(e.class, e.team, rand);
        }
        self.region = active;
    }

    /// Signs the team of the open e-mail, `ApplyTeamSigning` (`0x1004f2f0`):
    ///
    /// - an offer (class 6 or 10..15) without a team: the team of the e-mail becomes the player's,
    ///   the season grid is drawn and *Welcome Aboard!* arrives;
    /// - an offer (class 0) with a team: it becomes the promised team.
    pub fn sign_team(&mut self, rand: &mut crate::attract_24h::CrtRand) -> bool {
        let Some(e) = self.current_email().cloned() else {
            return false;
        };
        let without_team = self.player_team == 0;
        let offer = e.class == 6 || EXTRA_OFFER_CLASSES.contains(&e.class);
        let new_class = if offer && without_team {
            Some(1)
        } else if e.class == 0 {
            Some(8)
        } else {
            None
        };
        let mut grid = false;
        if let Some(c) = new_class {
            self.put_career_email(c, e.team, rand);
            let i = self
                .emails
                .iter()
                .position(|m| m.class == c)
                .unwrap_or(self.emails.len());
            self.selected = i;
            self.first_visible = 0;
            // `ApplyTeamSigning`: the stage (`DAT_1021f201`) and `FUN_10021840` are inside the "no
            // team" branch.
            if without_team {
                self.stage = Self::team_class(e.team);
                self.player_team = e.team;
                grid = true;
            } else if e.class == 0 {
                // Class 0 with a team: `e9b3 = team of the e-mail`, `e9b2 = 1`: it becomes the
                // promised one (used by *Skip to Next Season?* and screens 30/34).
                self.mut_career().promised_team = Some(e.team);
            }
        }
        let k = self.mut_career();
        if let Some(m) = k.emails.get_mut(k.selected) {
            m.read = true;
        }
        grid
    }

    /// The class of `team` (end of `ApplyTeamSigning`): `< 31` → 2, `< 61` → 0, the rest → 1;
    /// stored in `DAT_1021f201` ([`Championship::stage`]).
    pub fn team_class(team: u8) -> u8 {
        match team {
            0..=30 => 2,
            31..=60 => 0,
            _ => 1,
        }
    }

    /// Draws the season grid (`FUN_10021840`, called by `ApplyTeamSigning`): `N` =
    /// [`CARS_PER_CLASS`]`[c]` teams of the class `c` of the player's team, which is always in the
    /// list.
    pub fn draw_grid(&mut self, exist: &[u8], rand: &mut crate::attract_24h::CrtRand) {
        let class = Self::team_class(self.player_team);
        self.stage = class;
        let k = self.mut_career();
        let base = [31i32, 61, 1][class as usize];
        let n = CARS_PER_CLASS[class as usize];
        let mut marked = [false; 256];
        marked[usize::from(k.player_team)] = true;
        let valid = |t: i32, marked: &[bool; 256]| {
            (0..256).contains(&t)
                && exist.contains(&(t as u8))
                && !marked[t as usize]
                && t != 0x2c
        };
        k.standings.clear();
        let mut t: i32 = 0;
        for _ in 1..n {
            if !(base..base + 30).any(|e| valid(e, &marked)) {
                break;
            }
            while !valid(t, &marked) {
                t = (rand.rand() % 0x1e) as i32 + base;
            }
            marked[t as usize] = true;
            k.standings.push(Standing {
                team_id: t as u8,
                points: 0,
            });
        }
        k.standings.push(Standing {
            team_id: k.player_team,
            points: 0,
        });
    }

    /// The race points (first part of `FUN_10022e20`): for each place `i` of `0..N`, the entry of
    /// the standings with that car gets the points of the place, and the player's mark is added to
    /// the sum.
    pub fn score_race(&mut self, arrival: &[u32]) {
        let Some(&n) = CARS_PER_CLASS.get(usize::from(self.stage)) else {
            return;
        };
        let k = self.mut_career();
        let round = usize::from(k.round);
        if round >= championship_data::ROUNDS_PER_SEASON {
            return;
        }
        for (i, &points) in POINTS_PER_PLACE.iter().enumerate().take(n) {
            let t = arrival.get(i).copied().unwrap_or(0) as i32;
            if t < 1 {
                k.round_points[0][round] = 0;
                continue;
            }
            // The mark is added before knowing whether the team is in the standings (`0x1022eb20`).
            if i32::from(k.player_team) == t {
                k.note_sum += 100 - (i as i32 * 100) / (n as i32 - 1);
            }
            let Some(j) = k
                .standings
                .iter()
                .take(16)
                .position(|s| i32::from(s.team_id) == t)
            else {
                continue;
            };
            k.round_points[j][round] = points as u8;
            k.standings[j].points += points;
        }
    }

    /// The warning or the dismissal (second part of `FUN_10022e20`): with `r = round + 1` and the
    /// average `m = note_sum / r`, against the thresholds of the tier ([`tier_thresholds`]).
    pub fn warn_or_dismisses(&mut self, rand: &mut crate::attract_24h::CrtRand) -> bool {
        let k = self.career();
        let r = i32::from(k.round) + 1;
        let m = k.note_sum / r;
        let team = k.player_team;
        let promised = k.promised_team;
        let l = tier_thresholds(team);
        let last = r == championship_data::ROUNDS_PER_SEASON as i32;
        if r >= i32::from(l.dismiss_round) && m < i32::from(l.dismiss_mean) && !last {
            self.put_career_email(3, team, rand);
            let k = self.mut_career();
            k.player_team = 0;
            if let Some(p) = promised {
                self.put_career_email(9, p, rand);
                self.mut_career().promised_team = None;
            }
            return true;
        }
        if r >= i32::from(l.round_notice) && m < i32::from(l.mean_notice) && !last {
            self.put_career_email(2, team, rand);
        }
        false
    }

    /// The withdrawals (third part of `FUN_10022e20`): each offer (class 0) in the inbox whose
    /// conditions are no longer met is replaced by a *Withdrawal* (class 4).
    pub fn remove_offers(&mut self, rand: &mut crate::attract_24h::CrtRand) {
        let r = i32::from(self.career().round) + 1;
        let m = self.career().note_sum / r;
        let mut e = 0;
        while e < self.career().emails.len() {
            if matches!(self.career().emails[e].class, 0 | 6) {
                for l in (0..OFFER_TRIPLOS.len()).rev() {
                    for j in 0..16 {
                        let team = self.career().emails[e].team;
                        let [tier, mean_value, _] = OFFER_TRIPLOS[l][j];
                        if tier == team_tier(team)
                            && i32::from(REMOVED_ROUND[l][j]) <= r
                            && m < i32::from(mean_value)
                        {
                            self.put_career_email(4, team, rand);
                        }
                    }
                }
            }
            e += 1;
        }
    }

    /// The offers (fourth part of `FUN_10022e20`), only without a promised team (`DAT_1022e9b2 ==
    /// 0`): walks the rows `l` = 43..0 and the 16 triples, and sends an offer for each one the
    /// player's tier, average and round satisfy.
    pub fn offer_offers(&mut self, rand: &mut crate::attract_24h::CrtRand) {
        if self.career().promised_team.is_some() {
            return;
        }
        let r = i32::from(self.career().round) + 1;
        let m = self.career().note_sum / r;
        let mut blocked = false;
        for l in (0..OFFER_TRIPLOS.len()).rev() {
            for j in 0..16 {
                let [tier, mean_value, _] = OFFER_TRIPLOS[l][j];
                if tier != team_tier(self.career().player_team)
                    || i32::from(OFFER_ROUND[l][j]) > r
                    || i32::from(mean_value) > m
                {
                    continue;
                }
                let team = (1..=100u8)
                    .find(|&t| usize::from(team_tier(t)) == l)
                    .unwrap_or(100);
                let emails = &self.career().emails;
                if !emails.is_empty() {
                    let removed = emails.iter().filter(|e| e.class == 4);
                    if removed.clone().any(|e| e.team == team) {
                        blocked = true;
                    }
                    if removed.count() > 4 {
                        continue;
                    }
                }
                if team != 0x2c && !blocked {
                    self.put_career_email(0, team, rand);
                }
            }
        }
    }

    /// The result of a championship race (`FUN_10022e20`, called on the return to the frontend):
    /// the points ([`Championship::score_race`]), the warning or dismissal, the withdrawals, the
    /// offers and the next round.
    pub fn championship_result(
        &mut self,
        arrival: &[u32],
        rand: &mut crate::attract_24h::CrtRand,
    ) -> bool {
        self.score_race(arrival);
        let dismissed = self.warn_or_dismisses(rand);
        self.remove_offers(rand);
        self.offer_offers(rand);
        let k = self.mut_career();
        k.round = k.round.wrapping_add(1);
        dismissed
    }

    /// The standings in order (the drawing of 15, `DrawChampionshipStandings`, on entry): copies
    /// (team, points, slot) and sorts by descending points.
    pub fn sorted_standings(&self) -> Vec<(usize, Standing)> {
        let mut v: Vec<(usize, Standing)> =
            self.standings.iter().copied().enumerate().collect();
        for i in 0..v.len() {
            for j in i..v.len() {
                if v[i].1.points < v[j].1.points {
                    v.swap(i, j);
                }
            }
        }
        v
    }
}

//
// 8. The options (video, sound, controls)
//

/// A video detail option (screen 8): its name and choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetailOption {
    /// The title.
    pub name: &'static str,
    /// The choices, in order.
    pub choices: &'static [&'static str],
}

const ON: &[&str] = &["Off", "On"];

/// The 9 options of screen 8 (Video Detail Options), in the order of constructor `FUN_1002fce0`.
/// The text drawn is `"<name> <choice>"`. The ones that follow ([`DETAIL_IMPROVEMENTS`]: *HD Sky*,
/// *V-Sync*, *Frame Limit*, *Interpolation*, *Max Draw Distance*) are **improvements** and always
/// come before *Back*.
pub const VIDEO_DETAIL_LABEL: [DetailOption; 14] = [
    DetailOption {
        name: "Bilinear",
        choices: ON,
    },
    DetailOption {
        name: "Mipmapping",
        choices: ON,
    },
    DetailOption {
        name: "Car Specular",
        choices: ON,
    },
    DetailOption {
        name: "Lens Flare",
        choices: ON,
    },
    DetailOption {
        name: "Particle Fx",
        choices: ON,
    },
    DetailOption {
        name: "Car Detail",
        // "Max" is the improvement [`CAR_MAXIMUM`]; the other three are the original's.
        choices: &["Low", "Medium", "High", "Max"],
    },
    DetailOption {
        name: "Skid Marks",
        choices: ON,
    },
    DetailOption {
        name: "Track Light",
        choices: &["Single", "All"],
    },
    DetailOption {
        name: "Force 2MB Textures",
        choices: ON,
    },
    DetailOption {
        name: "HD Sky",
        choices: ON,
    },
    DetailOption {
        name: "V-Sync",
        choices: ON,
    },
    DetailOption {
        name: "Frame Limit",
        choices: &["Off", "30", "60", "75", "120", "144", "165", "240"],
    },
    DetailOption {
        name: "Interpolation",
        choices: ON,
    },
    DetailOption {
        name: "Max Draw Distance",
        choices: ON,
    },
];

/// **Improvement:** the limits of *Frame Limit*, in frames per second, in the order of the choices
/// of [`FRAME_LIMIT`] (`None` = *Off*, no limit, like the original).
pub const FPS_LIMITS: [Option<u32>; 8] =
    [None, Some(30), Some(60), Some(75), Some(120), Some(144), Some(165), Some(240)];

/// The maximum of modes per adapter on screen 1 (`0x40`; `FUN_10030960`).
pub const MODE_MAXIMUM: usize = 0x40;

/// The bits in the text of the mode (`"%dx%dx%d"`, screen 1). The original shows those of the
/// DirectDraw mode (16 or 32); here it always draws in 32.
pub const MODE_BITS: u32 = 32;

/// Improvement: how the game window fills the screen (the *Display Mode* line of screen 1). The
/// original always runs in exclusive full screen (DirectDraw).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayMode {
    /// A window with borders, the size of the chosen resolution.
    #[default]
    Windowed,
    /// A borderless window covering the whole monitor: the resolution is the monitor's.
    Borderless,
    /// Exclusive full screen, at the chosen resolution.
    Fullscreen,
}

impl DisplayMode {
    /// The modes in list order.
    pub const ALL: [DisplayMode; 3] = [DisplayMode::Windowed, DisplayMode::Borderless, DisplayMode::Fullscreen];

    /// The text of the value (in English; the app translates it).
    pub fn text(self) -> &'static str {
        match self {
            DisplayMode::Windowed => "Windowed",
            DisplayMode::Borderless => "Borderless",
            DisplayMode::Fullscreen => "Fullscreen",
        }
    }

    /// The position in the list ([`DisplayMode::ALL`]).
    pub fn index(self) -> usize {
        DisplayMode::ALL.iter().position(|m| *m == self).unwrap_or(0)
    }
}

/// The index of *Force 2MB Textures* in [`VIDEO_DETAIL_LABEL`].
pub const FORCE_2MB: usize = 8;

/// The index of *Car Detail* in [`VIDEO_DETAIL_LABEL`] (`+0x20e34` = `DAT_006eade8` in the `.exe`:
/// picks the car LOD thresholds, `lm24_engine::car::thresholds_for_detail`).
pub const CAR_DETAIL: usize = 5;

/// **Improvement:** the *Max* value of *Car Detail* (the 4th, after *High*). With it the cars are
/// always drawn at LOD 0 (the finest), whatever the distance. The original only has
/// Low/Medium/High; *Max* is stored apart (the improvements ini) and the `lemans.ini` field stays
/// *High*.
pub const CAR_MAXIMUM: u8 = 3;

/// **Improvement:** the index of *HD Sky* in [`VIDEO_DETAIL_LABEL`]. When on, the race reads the
/// sky from `sky4.dat` (the same sky at twice the resolution) instead of `sky2.dat`. In the
/// original it is `+0x20e28 = 2`, which only `LoadGraphicsDll` sets, with a track `n + 20` that the
/// installation does not have.
pub const HD_SKY: usize = 9;

/// **Improvement:** the index of *V-Sync* in [`VIDEO_DETAIL_LABEL`]. When on, each frame waits for
/// the monitor refresh (no tearing). Off by default (the original does not wait).
pub const V_SYNC: usize = 10;

/// **Improvement:** the index of *Frame Limit* in [`VIDEO_DETAIL_LABEL`]: the ceiling of frames per
/// second ([`FPS_LIMITS`]). *Off* by default (the original has no limit).
pub const FRAME_LIMIT: usize = 11;

/// **Improvement:** the index of *Interpolation* in [`VIDEO_DETAIL_LABEL`]. When on, each frame
/// draws the cars and the camera between the last two race steps, not only 30 times per second.
/// On by default (the original draws one frame per step).
pub const INTERPOLATION: usize = 12;

/// **Improvement:** the index of *Max Draw Distance* in [`VIDEO_DETAIL_LABEL`]. When on, the race
/// draws the cells of the whole map and the cars at any distance, instead of the original's 17 cells
/// (`0x6fd7b8 = 0x55`, divided by 5). On by default.
pub const MAX_DRAW_DISTANCE: usize = 13;

/// The lines of screen 8 that are improvements, in the order they appear (after the original's).
pub const DETAIL_IMPROVEMENTS: [usize; 5] =
    [HD_SKY, V_SYNC, FRAME_LIMIT, INTERPOLATION, MAX_DRAW_DISTANCE];

/// The detail options (screen 8). `values[i]` is the shared field that option `i` reads and writes:
/// `+0x20e1c`, `+0x20e20`, `+0x20e24`, `+0x20e2c`…
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoDetail {
    /// The chosen index in each of the first 8 options (`0`..`choices.len()-1`).
    pub values: [u8; 8],
    /// *Force 2MB Textures* (`DAT_1024f028`). Without *install* it is always on, see
    /// [`Menus::apply_detail`].
    pub force_2mb: bool,
    /// *HD Sky* ([`HD_SKY`], improvement): the sky of `sky4.dat`. Off by default (the original).
    pub hd_sky: bool,
    /// *Car Detail Max* ([`CAR_MAXIMUM`], improvement): cars always at LOD 0. On by default; when
    /// on, `values[CAR_DETAIL]` stays *High* (the original's).
    pub car_maximum: bool,
    /// *V-Sync* ([`V_SYNC`], improvement). Off by default (the original).
    pub vsync: bool,
    /// *Frame Limit* ([`FRAME_LIMIT`], improvement): the index in [`FPS_LIMITS`]. `0` (*Off*) by
    /// default (the original).
    pub frame_limit: u8,
    /// *Interpolation* ([`INTERPOLATION`], improvement). On by default.
    pub interpolation: bool,
    /// *Max Draw Distance* ([`MAX_DRAW_DISTANCE`], improvement). On by default.
    pub max_draw_distance: bool,
}

impl Default for VideoDetail {
    /// The values `FUN_10019140` sets when the structure was not read yet (`+0x18 == 0`):
    /// everything `1`, except *Car Detail* and a few others. The *Car Detail* line shows *Max* (the
    /// improvement [`VideoDetail::car_maximum`], on by default).
    fn default() -> Self {
        Self {
            values: [1, 1, 1, 1, 1, 2, 1, 1],
            force_2mb: true,
            hd_sky: false,
            car_maximum: true,
            vsync: false,
            frame_limit: 0,
            interpolation: true,
            max_draw_distance: true,
        }
    }
}

impl VideoDetail {
    /// The value of option `i` (0..9; 8 is `force_2mb`, 9 is `hd_sky`).
    pub fn value(&self, i: usize) -> u8 {
        match i {
            FORCE_2MB => self.force_2mb as u8,
            HD_SKY => self.hd_sky as u8,
            V_SYNC => self.vsync as u8,
            FRAME_LIMIT => self.frame_limit,
            INTERPOLATION => self.interpolation as u8,
            MAX_DRAW_DISTANCE => self.max_draw_distance as u8,
            CAR_DETAIL if self.car_maximum => CAR_MAXIMUM,
            _ => self.values.get(i).copied().unwrap_or(0),
        }
    }

    /// Changes option `i` by `this_step` (±1) without wrap, like a type 0 list of `FUN_1001aa00`.
    /// Returns `true` if the value changed.
    pub fn cycle(&mut self, i: usize, this_step: i32) -> bool {
        let Some(op) = VIDEO_DETAIL_LABEL.get(i) else {
            return false;
        };
        let n = op.choices.len() as i32;
        if n == 0 {
            return false;
        }
        let before = self.value(i);
        let new = (before as i32 + this_step).clamp(0, n - 1) as u8;
        match i {
            FORCE_2MB => self.force_2mb = new != 0,
            HD_SKY => self.hd_sky = new != 0,
            V_SYNC => self.vsync = new != 0,
            FRAME_LIMIT => self.frame_limit = new,
            INTERPOLATION => self.interpolation = new != 0,
            MAX_DRAW_DISTANCE => self.max_draw_distance = new != 0,
            CAR_DETAIL => {
                self.car_maximum = new == CAR_MAXIMUM;
                self.values[i] = new.min(CAR_MAXIMUM - 1);
            }
            _ => self.values[i] = new,
        }
        new != before
    }

    /// The largest value the field of option `i` (0..7) can have in `lemans.ini`: the original's
    /// (without the *Max* of *Car Detail*, which is an improvement).
    pub fn max_in_file(i: usize) -> u8 {
        let n = VIDEO_DETAIL_LABEL.get(i).map_or(1, |op| op.choices.len()) as u8;
        if i == CAR_DETAIL {
            CAR_MAXIMUM - 1
        } else {
            n.saturating_sub(1)
        }
    }

    /// The frames-per-second ceiling of *Frame Limit* (`None` = no limit).
    pub fn fps_limit(&self) -> Option<u32> {
        FPS_LIMITS.get(usize::from(self.frame_limit)).copied().flatten()
    }

    /// The text of the chosen value of option `i`.
    pub fn text(&self, i: usize) -> &'static str {
        VIDEO_DETAIL_LABEL
            .get(i)
            .and_then(|op| op.choices.get(self.value(i) as usize).copied())
            .unwrap_or("")
    }
}

/// A sound device (the 300 B record at `+0x1f6e0 + i×300`). The host fills the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundDevice {
    /// The name (64 B at `+0x1f6e0 + i×300`).
    pub name: String,
    /// Whether the device has 3D (`+0x1f760 + i×300`).
    pub has_3d: bool,
    /// 3D is on (`+0x1f764 + i×300`); written by line 1.
    pub som3d: bool,
    /// The speaker mode, 1..5 (`+0x1f778 + i×300`; see [`SPEAKERS`]); written by line 6.
    pub speakers: u8,
}

/// The sound options (screen 2). 3D and speakers are per device; volumes and channels are global.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundOptions {
    /// The devices enumerated by the host (`+0x20c54` = how many). Empty = the "unavailable" state.
    pub devices: Vec<SoundDevice>,
    /// The chosen device (`+0x20c58`).
    pub device: usize,
    /// Volume of the sounds, `0.0..=1.0` (`+0x20c5c`; `0.0` = off, `FUN_1002ce00` returns at once).
    pub sound_volume: f32,
    /// Music volume, `0.0..=1.0` (`+0x20c64`).
    pub music_volume: f32,
    /// Commentary volume, `0.0..=1.0` (`+0x20c60`).
    pub commentary_volume: f32,
    /// The channels (`+0x20c68`; 8/16/32/64, or [`CHANNELS_WITHOUT_LIMIT`]); written by line 5 (see
    /// [`Menus::apply_sound`]).
    pub channels: u32,
    /// Where the race music comes from (improvement; line 7).
    pub music_origin: MusicOrigin,
    /// The CD drives with audio tracks (e.g. `"J:"`), enumerated by the host on entering screen 2
    /// (improvement; line 8).
    pub cd_readers: Vec<String>,
    /// The drive chosen on line 8; `None` = *Automatic* (the default `cdaudio`, or the first drive
    /// with audio tracks).
    pub cd_reader: Option<String>,
    /// *Pause Music* (improvement): the race pause menu pauses the music. `false` = as the original
    /// (the pause does not stop the CD).
    pub music_pause: bool,
}

impl SoundOptions {
    /// The choices of line 8: *Automatic* and the drives with audio tracks; the chosen one is kept
    /// even without a music CD.
    pub fn cd_reader_choices(&self) -> Vec<Option<String>> {
        let mut v: Vec<Option<String>> = std::iter::once(None)
            .chain(self.cd_readers.iter().cloned().map(Some))
            .collect();
        if self.cd_reader.is_some() && !v.contains(&self.cd_reader) {
            v.push(self.cd_reader.clone());
            v[1..].sort();
        }
        v
    }
}

/// Where the race music comes from (improvement). The original only has the CD drive
/// (`crate::cd_music`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MusicOrigin {
    /// The music CD in the Windows drive (`cdaudio`), as the original.
    #[default]
    AudioCd,
    /// The files of the music folder (`%LOCALAPPDATA%\Le Mans 24 Hours\music`), by name.
    Folder,
    /// The music player open on the PC (Spotify, browser…), controlled through the Windows media
    /// controls (improvement).
    MultimediaApp,
}

impl MusicOrigin {
    /// The index in the list of line 7.
    pub fn index(self) -> usize {
        match self {
            MusicOrigin::AudioCd => 0,
            MusicOrigin::Folder => 1,
            MusicOrigin::MultimediaApp => 2,
        }
    }

    /// How many choices line 7 has.
    pub const HOW_MANY: usize = 3;

    /// Choice `i` of the list (0 = CD, 1 = folder, other = the media app).
    pub fn from_index(i: usize) -> Self {
        match i {
            0 => MusicOrigin::AudioCd,
            1 => MusicOrigin::Folder,
            _ => MusicOrigin::MultimediaApp,
        }
    }

    /// The English text of the value (translated in the app).
    pub fn text_en(self) -> &'static str {
        match self {
            MusicOrigin::AudioCd => "Audio CD",
            MusicOrigin::Folder => "Folder",
            MusicOrigin::MultimediaApp => "Media App",
        }
    }
}

/// The value of [`SoundOptions::channels`] for *Unlimited* (the fifth choice of *Channels*,
/// improvement; the original only has 8/16/32/64).
pub const CHANNELS_WITHOUT_LIMIT: u32 = 128;

/// How many choices the *Channels* line has: the original's 4 and *Unlimited*.
pub const CHANNEL_CHOICES: usize = 5;

/// The voice limit of `sound.dll` (`DAT_100193f0`) given by the *Channels* option. `None` = no
/// limit.
pub fn voice_limit(channels: u32) -> Option<usize> {
    (channels != CHANNELS_WITHOUT_LIMIT).then_some(channels as usize)
}

impl Default for SoundOptions {
    /// The defaults without `lemans.ini` and without devices: device `+0x20c58 = 0` and the three
    /// volumes `+0x20c5c/60/64 = 1.0` (`FUN_10019140`); the channels `+0x20c68 = 0x28` (40) from the
    /// exe's `Globals_BEGIN` (`0x6eac1c`). Each device the enumeration (`FUN_1002c4a0`) finds
    /// changes the channels to 32 (≤ 32 free hardware buffers) or 64: see
    /// `profile::apply_defaults`.
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            device: 0,
            sound_volume: 1.0,
            music_volume: 1.0,
            commentary_volume: 1.0,
            channels: 40,
            music_origin: MusicOrigin::AudioCd,
            cd_readers: Vec::new(),
            cd_reader: None,
            music_pause: true,
        }
    }
}

impl SoundOptions {
    /// Whether the sound is on (`0.0` turns it off, as in `FUN_1002ce00`).
    pub fn on(&self) -> bool {
        self.sound_volume > 0.0
    }

    /// Whether the commentary is on (`DAT_10095584 = (commentary volume ≠ 0)`,
    /// `0x1002d519`..`0x1002d532`).
    pub fn commentary_on(&self) -> bool {
        self.commentary_volume != 0.0
    }

    /// The chosen device, if it exists.
    pub fn device(&self) -> Option<&SoundDevice> {
        self.devices.get(self.device)
    }
}

/// What the lists of screen 2 hold (`+4` of each list: the chosen value) and the type constructor
/// `FUN_1002d8d0` gave each line. Built on entry and applied while the screen is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SoundLists {
    /// Whether there were devices on entry (`+0x20c54 > 0`). Without them lines 2..6 are text.
    pub with_device: bool,
    /// Whether the device had 3D on entry. Without it line 1 is the text *3D Sound Unavailable*.
    pub with_3d: bool,
    /// Line 0: the device index (0..min(n,16)−1).
    pub device: usize,
    /// Line 1: `0` = *3D Sound On*, `1` = *Off*.
    pub som3d: usize,
    /// Line 5: `0..3` = 8/16/32/64 channels, `4` = *Unlimited* (improvement). It can be 32 (outside
    /// the list): what the constructor sets for any other `+0x20c68`.
    pub channels: usize,
    /// Line 6: `0..4` (see [`SPEAKERS`]).
    pub speakers: usize,
    /// Line 7 (improvement): [`MusicOrigin::index`].
    pub music_origin: usize,
}

/// The options (video, sound, controls) edited by screens 1/2/3/8/21.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Video (resolution/V-Sync/limiter/filtering), see `crate::video`.
    pub video: ConfigVideo,
    /// The 9 detail options (screen 8).
    pub detail: VideoDetail,
    /// The menu sound (screen 2).
    pub sound: SoundOptions,
    /// The controls (`Mapping` of `crate::input`; screens 3/5/37).
    pub control_list: Mapping,
    /// The language (0..5; `DAT_1024f0c0`; screens 21/36).
    pub language: u8,
    /// The video adapters (`enum.dll` in the original; here `lm24-app` enumerates them).
    pub adapters: Vec<String>,
    /// The index of the chosen adapter (`+0x20c4c`).
    pub adapter: usize,
    /// The index of the chosen mode (`+0x20c50`), in [`Options::mode_list`].
    pub mode: usize,
    /// The modes of the chosen adapter (in the original, entries `"%dx%dx%d"` at
    /// `+0x1f50/+0x1f54/+0x1f58 + adapter×0x3238 + m×0x30`), filled by the host.
    pub modes: Vec<Resolution>,
    /// Improvement: the *Display Mode* line of screen 1. The resolution on line 1 changes in
    /// every mode; [`DisplayMode::Borderless`] is a window without borders of that size.
    pub display_mode: DisplayMode,
    /// Whether the game was *installed* (`DAT_101e28f8 != 0`). Changes screen 8 (9 or 10 items);
    /// without it *Force 2MB Textures* is always on.
    pub install: bool,
    /// The controller names (screen 3, line 0), without the mouse; enumerated by the host.
    pub controls: Vec<String>,
    /// The index of the chosen controller in [`Options::controls`].
    pub controller: usize,
    /// Whether the controller has force feedback (`+0x98` of the record). Without it the screen
    /// shows "Force Feedback Unavailable".
    pub available_ffb: bool,
    /// Improvement: the last device touched was the pad; set by the host, which then draws the
    /// footers with button glyphs instead of keys.
    pub controller_glyphs: bool,
    /// Improvement: the brand of the connected controller, which decides the glyphs. Set by the
    /// host.
    pub controller_family: ControllerFamily,
    /// Improvement: the host has a pad next to the keyboard and set it as the second name of
    /// [`Options::controls`] (the first is the keyboard).
    pub controller_to_side: bool,
    /// Improvement: whose map screen 5 shows (*Define Keys*, *Define Controller* or *Define
    /// Wheel*).
    pub setting: MapDevice,
    /// Improvement: the host has a wheel connected.
    pub steering_wheel_to_side: bool,
    /// Improvement: the device chosen in *Controller Type*: keyboard only, or the pad or the wheel
    /// next to it. If it is not connected, the other one is used.
    pub preferred_device: MapDevice,
    /// The wheel map ([`Mapping::modern_steering_wheel`] by default) and its *Force Feedback*.
    pub steering_wheel_controls: Mapping,
    /// Improvement: the map of the pad next to the keyboard ([`Mapping::controller`] by default).
    pub controller_controls: Mapping,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            video: ConfigVideo::default(),
            detail: VideoDetail::default(),
            sound: SoundOptions::default(),
            control_list: Mapping::keyboard(),
            language: 0,
            adapters: Vec::new(),
            adapter: 0,
            mode: 0,
            display_mode: DisplayMode::default(),
            modes: Vec::new(),
            install: false,
            controls: Vec::new(),
            controller: 0,
            available_ffb: false,
            controller_glyphs: false,
            controller_family: ControllerFamily::default(),
            controller_to_side: false,
            setting: MapDevice::Keyboard,
            steering_wheel_to_side: false,
            preferred_device: MapDevice::SteeringWheel,
            steering_wheel_controls: Mapping::modern_steering_wheel(),
            controller_controls: Mapping::controller(),
        }
    }
}

impl Options {
    /// The device that drives next to the keyboard, which always works. `Keyboard` = only the
    /// keyboard.
    pub fn active_device(&self) -> MapDevice {
        self.preferred_device.or_on(self.controller_to_side, self.steering_wheel_to_side)
    }

    /// The values of *Controller Type*, from left to right: the keyboard and what is connected.
    fn choice_devices(&self) -> Vec<MapDevice> {
        let mut v = vec![MapDevice::Keyboard];
        if self.controller_to_side {
            v.push(MapDevice::Controller);
        }
        if self.steering_wheel_to_side {
            v.push(MapDevice::SteeringWheel);
        }
        v
    }

    /// The values of *Controller Type* and the index of the active one.
    fn device_choice(&self) -> (Vec<MapDevice>, usize) {
        let v = self.choice_devices();
        let i = v.iter().position(|a| *a == self.active_device()).unwrap_or(0);
        (v, i)
    }

    /// The symbols for the footers: those of the pad, if it is the device in use; otherwise `None`.
    pub fn glyph_family(&self) -> Option<ControllerFamily> {
        self.controller_glyphs.then_some(self.controller_family)
    }

    /// Whether screen 5 edits the map of the pad (opened from *Define Controller*).
    pub fn edit_controller(&self) -> bool {
        self.controller_to_side && self.setting == MapDevice::Controller
    }

    /// Whether screen 5 edits the map of the wheel (opened from *Define Wheel*).
    pub fn edit_steering_wheel(&self) -> bool {
        self.steering_wheel_to_side && self.setting == MapDevice::SteeringWheel
    }

    /// The map screen 5 shows and edits: that of the keyboard ([`Options::control_list`], as in the
    /// original) or that of the device it was opened for.
    pub fn key_map(&self) -> &Mapping {
        if self.edit_controller() {
            &self.controller_controls
        } else if self.edit_steering_wheel() {
            &self.steering_wheel_controls
        } else {
            &self.control_list
        }
    }

    /// The same, mutable.
    pub fn key_map_mut(&mut self) -> &mut Mapping {
        if self.edit_controller() {
            &mut self.controller_controls
        } else if self.edit_steering_wheel() {
            &mut self.steering_wheel_controls
        } else {
            &mut self.control_list
        }
    }

    /// The map of calibration and FFB (screens 3 and 37): that of [`Options::active_device`];
    /// without one, [`Options::control_list`].
    pub fn edited_map(&self) -> &Mapping {
        match self.active_device() {
            MapDevice::SteeringWheel => &self.steering_wheel_controls,
            MapDevice::Controller => &self.controller_controls,
            MapDevice::Keyboard => &self.control_list,
        }
    }

    /// The same, mutable.
    pub fn edited_map_mut(&mut self) -> &mut Mapping {
        match self.active_device() {
            MapDevice::SteeringWheel => &mut self.steering_wheel_controls,
            MapDevice::Controller => &mut self.controller_controls,
            MapDevice::Keyboard => &mut self.control_list,
        }
    }

    /// The mode list of screen 1: the [`Options::modes`] of the adapter, up to `0x40`. If the host
    /// has not filled them yet, a fallback list.
    pub fn mode_list(&self) -> Vec<Resolution> {
        if self.modes.is_empty() {
            COMMON_RESOLUTIONS
                .iter()
                .map(|(l, a)| Resolution::new(*l, *a))
                .collect()
        } else {
            self.modes.iter().take(MODE_MAXIMUM).copied().collect()
        }
    }

    /// The chosen resolution: `mode` of [`Options::mode_list`]; outside it, that of `ConfigVideo`.
    pub fn resolution(&self) -> Resolution {
        self.mode_list()
            .get(self.mode)
            .copied()
            .unwrap_or(self.video.resolution)
    }

    /// Changes the resolution (stores it in `ConfigVideo` and updates `mode` if it is in the list).
    pub fn set_resolution(&mut self, r: Resolution) {
        self.video.resolution = r;
        if let Some(i) = self.mode_list().iter().position(|m| *m == r) {
            self.mode = i;
        }
    }

    /// Changes the resolution through [`Options::mode_list`], without wrap. Returns `true` if it
    /// changed.
    pub fn cycle_resolution(&mut self, this_step: i32) -> bool {
        let list = self.mode_list();
        let n = list.len() as i32;
        if n == 0 {
            return false;
        }
        let i = if list.get(self.mode) == Some(&self.video.resolution) {
            self.mode as i32
        } else {
            list
                .iter()
                .position(|m| *m == self.video.resolution)
                .unwrap_or(0) as i32
        };
        let new = (i + this_step).clamp(0, n - 1) as usize;
        let changed = new as i32 != i;
        self.mode = new;
        self.video.resolution = list[new];
        changed
    }

    /// Changes the display mode (improvement; a list without wrap, like the others of screen 1).
    /// Returns `true` if it changed.
    pub fn cycle_display_mode(&mut self, this_step: i32) -> bool {
        let n = DisplayMode::ALL.len() as i32;
        let new = DisplayMode::ALL[(self.display_mode.index() as i32 + this_step).clamp(0, n - 1) as usize];
        let changed = new != self.display_mode;
        self.display_mode = new;
        changed
    }

    /// Changes the adapter, without wrap (a type 0 list). Does nothing if the host has not
    /// enumerated them. Returns `true` if it changed.
    pub fn cycle_adapter(&mut self, this_step: i32) -> bool {
        let n = self.adapters.len() as i32;
        if n == 0 {
            return false;
        }
        let before = self.adapter;
        self.adapter = (self.adapter as i32 + this_step).clamp(0, n - 1) as usize;
        self.mode = self.mode.min(self.mode_list().len().saturating_sub(1));
        self.adapter != before
    }
}

//
// 9. The block of a screen, the state machine and the layout
//

/// The `0x294` block of a screen, only with the fields used here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenBlock {
    /// `+4`: the sub-state of the screen (`0` = just entered). On screen 11 it is the page.
    pub sub_state: i32,
    /// `+0x284`: the selected index.
    pub selected: usize,
    /// `+0x288`: the style/layout.
    pub style: u8,
    /// `+0x28c`: the visible items.
    pub visible: usize,
    /// `+0x290`: the confirmation flag.
    pub confirmation: bool,
}

/// Where each element of the screen is drawn, in original pixels (640×480).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// The title (centre).
    pub title: [f32; 2],
    /// The centre of the item list.
    pub list: [f32; 2],
    /// The left footer.
    pub left_footer: [f32; 2],
    /// The right footer.
    pub right_footer: [f32; 2],
    /// The clock (Windows time; `FUN_10016630(540, 120)`).
    pub clock: [f32; 2],
    /// The centre of the background.
    pub background: [f32; 2],
}

/// The layout of the main menu: list at `y = 240`, footers at `(30, 462)` and `(610, 462)`, clock
/// at `(540, 120)`.
pub const MAIN_MENU_LAYOUT: Layout = Layout {
    title: [320.0, 60.0],
    list: [320.0, 240.0],
    left_footer: [30.0, 462.0],
    right_footer: [610.0, 462.0],
    clock: [540.0, 120.0],
    background: [320.0, 240.0],
};

/// The layout of the other screens: title on top, list in the centre, footer at the bottom.
pub const LAYOUT_PATTERN: Layout = Layout {
    title: [320.0, 60.0],
    list: [320.0, 240.0],
    left_footer: [30.0, 462.0],
    right_footer: [610.0, 462.0],
    clock: [540.0, 120.0],
    background: [320.0, 240.0],
};

/// The state machine of the menus.
#[derive(Debug, Clone, PartialEq)]
pub struct Menus {
    /// `DAT_101f9930`: the current screen (0..49).
    pub screen: u8,
    /// `DAT_101e29a0`: the previous screen (Escape / "Main Menu" returns here).
    pub previous: u8,
    /// `DAT_101e29a0 == 0x21` on arrival at Championship screen 12: set by the exit of 33
    /// (`FUN_10049e80`). No screen on the path 12 -> 14 -> race -> 14/33 -> 12 writes `29a0` again
    /// (*View Car* `ViewCarAction` does not and 14 only exits to 12), so the mark is only cleared
    /// when leaving 12 for another screen (all those exits write it). The rewrite's *previous*
    /// changes on every screen and cannot be used for this.
    pub email_from_telemetry: bool,
    /// The blocks of the 50 screens (`0x294` each).
    pub blocks: Vec<ScreenBlock>,
    /// The state shared with the race.
    pub game: Game,
    /// O *Championship*.
    pub campaign: Championship,
    /// The options (video/sound/controls).
    pub options: Options,
    /// The confirmation box in progress (`DAT_101e2e14`).
    pub box_: Option<Box>,
    /// `DAT_101e28fc`: already saved in this session (`WriteCareerSave` sets 1; `frontend_init` and
    /// `FUN_1004e790` set 0).
    pub already_saved: bool,
    /// The name of the current save (`DAT_1024eeb4`: `"default"` in a new game; the name of the
    /// `.sav` after loading or saving). Also the source for copying the `.lma`/`.lmp`.
    pub current_save_name: String,
    /// The save in progress overwrites a game of the list (*Overwrite* box, `0x10044c60`): then
    /// `DAT_1024eeb4` only changes if it was not `"default"`.
    pub save_per_top: bool,
    /// `DAT_101e2e1c` after the box closes: screen 6 reopens the box with it. Screen 0 sets it to 0
    /// on entry (`DrawMainMenu`) and when opening the box.
    pub box_highlight: bool,
    /// The pop-up message (`DAT_1024e700`).
    pub message: Option<usize>,
    /// How long the message has been on screen, in ms (`DAT_101e29d8`, in frames in the original:
    /// it closes after `3 × fps` frames, 3 s).
    pub message_ms: u32,
    /// The ***End of Season*** notice in progress: how many seconds it has been on screen (`None` =
    /// none). See [`Menus::open_end_of_season_notice`].
    pub end_of_season_notice: Option<f32>,
    /// Save and quit (`DAT_101e2e18`): "Yes" of *Save Game Before Quitting?* goes to screen 20 with
    /// this flag; once saved, the game quits when message 1 closes.
    pub exit_after_of_save: bool,
    /// The mode of the save screen (`DAT_101eca60`).
    pub save_mode: Option<SaveMode>,
    /// The *Qualify* option of screen 40 (`DAT_101f7888 + 4`): `false` = 1 lap, `true` = 3.
    pub n3_lap_qualifying: bool,
    /// Screen 16: whether the 24 Hours qualifying has 3 laps (`DAT_101f3aa8` = 1).
    pub the_3_lap_qualifying_le_mans: bool,
    /// Screen 13: the unread e-mails of the active career, counted only once, on entry
    /// (`DAT_101e2fa4`, `FUN_10051370`).
    pub by_read_from_13: usize,
    /// Screen 16: the index of the duration (`DAT_101f3ad0`, 0..5 in [`DURATIONS_LE_MANS`]).
    pub duration_le_mans: usize,
    /// The saved games (`*.sav`, without extension; at most [`SAVE_MAXIMUM`]): the list of screen
    /// 20 (`0x101ed320[]`), filled by the host.
    pub saved_games: Vec<String>,
    /// The header of the game selected on screen 20 (`DAT_101e2d6c`, `Save: <ctime>`), read by the
    /// host ([`Request::ReadGameHeader`] → [`Menus::set_header`]).
    pub save_header: Option<String>,
    /// The text of the *Empty* item of screen 20 in the current language
    /// (`PTR_s_Empty_1008629c[DAT_1024f0c0]`): a new name is compared with it (`DrawSaveGameMenu`,
    /// `__strcmpi` against every list entry). The engine only knows English; the app sets the
    /// translation read from `frontend.dll`.
    pub empty_in_language: String,
    /// One of the 15 [`NAME_CODES`] was accepted on screen 45 (`DAT_101e2e10`).
    pub accepted_code: bool,
    /// `DAT_101e28f0` (`makeitpeasy` = `true`, `makeitnormal` = `false`): easy difficulty.
    pub easy: bool,
    /// `prevoff`: `player + 0x20c3c = 1.0`.
    pub prevoff: bool,
    /// `speedo3`/`speedo2`: `player + 0x20e40` (0 = none; only the codes write it), see
    /// [`crate::car_codes`].
    pub code_speedo: u8,
    /// The block of 22 fields of the last car code (`Toyota1999`…); the code opens the race at
    /// once ([`RaceOrigin::CarCode`]).
    pub test_block: Option<crate::car_codes::TestBlock>,
    /// The index (in [`NAME_CODES`]) of the code waiting for the end of the 1 s flash
    /// (`FUN_10040750`: `_DAT_101e2d0c > 1.0`); `None` = none.
    pub pending_code: Option<usize>,
    /// The clock of the code flash (`_DAT_101e2d0c`), in seconds.
    pub code_time: f32,
    /// The global accumulator of the flash (`_DAT_101e2e20`, only `FUN_10048220`): adds `dt` per
    /// frame on screens 13/9/12/0 while [`Menus::accepted_code`] is on.
    pub flash_accumulator: f32,
    /// Whether the player's 24 Hours snapshots `[.lma, .lmp]` exist (`FUN_1003f130`). Filled by the
    /// host.
    pub snapshots_le_mans: [bool; 2],
    /// The numbers of the existing teams (car table of `frontend.dll`, `+0x000`), filled by the
    /// host. Used to draw the grid.
    pub teams_that_exist: Vec<u8>,
    /// The car models (sections `LMCARnn` of `lmcars.trk`), filled by the host.
    pub models: Vec<u32>,
    /// The index of the chosen model.
    pub model_index: usize,
    /// The cars of each cup (`lmcds.dat`, section 3: `+0xF4` count, `+0xF5..` numbers), filled by
    /// the host. Empty = screen 11 uses the car models.
    pub cup_cars: Vec<Vec<u32>>,
    /// The list of screen 11 (`0x101ede60[]`), built on entry ([`arcade_car_list`]).
    pub select_cars: Vec<u32>,
    /// The position in that list (`DAT_101ede1c`); the car shown is `DAT_101ee704`.
    pub car_position: usize,
    /// The team of the 24 Hours e-mail in *View Car* (`DAT_1024dcc5`, the car of screen 17).
    pub view_team_24h: u8,
    /// The line of the *Car Setup* page (`DAT_101ede18`, 0..3).
    pub car_setup_line: usize,
    /// The installed tracks (`Data\trackNN`) shown on screen 18, filled by the host.
    pub tracks: Vec<u32>,
    /// All the installed tracks; those of [`Menus::open_tracks`] found here are added to the list
    /// of 18.
    pub installed_tracks: Vec<u32>,
    /// The tracks whose "available" byte `0x1024e380 + n×0x21` was set after the start
    /// ([`CUP_TRACKS`] and [`CODE_TRACK`]).
    pub open_tracks: Vec<u32>,
    /// The index of the track chosen on screen 18.
    pub track_index: usize,
    /// The value of the *Time* line of screen 18 (`DAT_101f3ff8 + 4`, 0..3): constructor
    /// `FUN_1003dba0` sets 2 (*Midday*); the update copies it to `+0x20e58`.
    pub hour_index: u32,
    /// How many menu frames have run.
    pub frames: u64,
    /// The cursor of screen 21 (`DAT_101e2d20`, 0..3): the corner of the progress image in a 2×2
    /// grid by rows (0 = top left, 1 = top right, 2 = bottom left, 3 = bottom right).
    pub progress_cursor: u8,
    /// The animation between the corners of screen 21 (`DAT_101e2d2c` / `DAT_101e2d30`).
    pub progress_animation: ProgressAnimation,
    /// The animations of screen 18 (track turn, name, entry masks).
    pub track_animation: TrackAnimation,
    /// The state of screen 32 (the demo's *Select Track*; `select_track_demo.rs`).
    pub select_track_demo: crate::select_track_demo::DemoSelectTrack,
    /// The track of screen 38 (`DAT_101ece40`), set by the item chosen on 39.
    pub record_track: u8,
    /// The column (mode) of 38 (`DAT_101ece20`): 0 or −1.
    pub record_column: i32,
    /// The row (class) of 38 (`DAT_101ece2c`): 0, −1 or −2.
    pub record_line: i32,
    /// The slide animation of 38.
    pub record_animation: RecordAnimation,
    /// The `trackNN.rec` files read (`Data\Records`), by track number, filled by the host.
    pub track_records: std::collections::HashMap<u8, Vec<lm24_data::rec::RecordBlock>>,
    /// The lists of screen 2 (built by constructor `FUN_1002d8d0` on entry).
    pub sound_lists: SoundLists,
    /// Screen 5 waiting for a key for action `i` (0..14), *Waiting for Input* (`DAT_101ee734`
    /// keyboard, `DAT_101ee720` controller).
    pub waiting_key: Option<usize>,
    /// The pending language of screen 36 (`DAT_101e2df0`, 0..5): what the arrows choose and the
    /// flag and video show. It becomes [`Options::language`] only on confirmation.
    pub pending_language: u8,
    /// Phase 2 of screen 36 (`DAT_101e2df4 != 0`): typing the name.
    pub writing_name: bool,
    /// The save name being typed on screen 20 (`DAT_101ed2e0`; `Some` = *Enter Game Name:*).
    pub save_name: Option<String>,
    /// The *New Game* name on screen 46 (`DAT_101e2d84`): `FUN_10045fc0` copies it from the player
    /// name only on entry (`DAT_101ef624 == 0`); cancelling with `'!'` keeps what was typed and the
    /// next *Yes* resumes it.
    pub new_game_name: String,
    /// The player's name typed on screen 36 (`DAT_101e2dc0`, 16 B, up to 15 characters). Starts
    /// empty.
    pub player_name: String,
    /// The mode of screen 22 (`DAT_101e2cf0`).
    pub replay_mode: ReplayMode,
    /// The list of screen 22 (`DAT_101ed320`, entries of `0x1e` B): the replay names without
    /// extension (at most [`REPLAY_MAXIMUM`]) and, in save mode, *Empty*.
    pub list_replays: Vec<String>,
    /// Whether there is a `replay.rac` to save (`DAT_101ed190 == 0`). Only used in save mode.
    pub replay_to_keep: bool,
    /// The data of screen 33 (*Telemetry*): what the test race left at `+0x210b4` onwards, recorded
    /// by [`crate::telemetry`].
    pub telemetry: TelemetryData,
    /// The drawing/input state of screen 33 ([`TelemetryState`]).
    pub telemetry_state: TelemetryState,
    /// The result of the 24 Hours shown on screen 31: the team ids in arrival order (`+0x20d44`, 24
    /// `int` read by `FUN_10056b80`).
    pub n24h_result: Vec<u8>,
    /// The state of the cup cycle 10 → 4 → 24 → 25/26 (see [`CupCycle`]).
    pub cup: CupCycle,
    /// `DAT_101e28ec`: the idle seconds on screen 0 (at 120 the demo starts;
    /// [`Menus::count_stopped_time`]).
    pub stopped_101e28ec: f32,
    /// `DAT_1024eec8`: the first frame after `FUN_10019140` does not count.
    pub skip_1024eec8: bool,
}

impl Default for Menus {
    fn default() -> Self {
        let blocks = SCREENS
            .iter()
            .map(|e| ScreenBlock {
                sub_state: 0,
                selected: 0,
                style: e.style,
                visible: e.visible,
                confirmation: false,
            })
            .collect();
        Self {
            screen: MAIN_MENU,
            previous: MAIN_MENU,
            email_from_telemetry: false,
            blocks,
            game: Game::default(),
            campaign: Championship::default(),
            options: Options::default(),
            box_: None,
            already_saved: false,
            current_save_name: "default".to_string(),
            save_per_top: false,
            box_highlight: false,
            message: None,
            message_ms: 0,
            end_of_season_notice: None,
            exit_after_of_save: false,
            save_mode: None,
            n3_lap_qualifying: false,
            the_3_lap_qualifying_le_mans: false,
            by_read_from_13: 0,
            duration_le_mans: 0,
            saved_games: Vec::new(),
            save_header: None,
            empty_in_language: "Empty".to_string(),
            accepted_code: false,
            easy: false,
            prevoff: false,
            code_speedo: 0,
            test_block: None,
            pending_code: None,
            code_time: 0.0,
            flash_accumulator: 0.0,
            snapshots_le_mans: [false; 2],
            teams_that_exist: Vec::new(),
            models: Vec::new(),
            model_index: 0,
            cup_cars: Vec::new(),
            select_cars: Vec::new(),
            car_position: 0,
            view_team_24h: 0,
            car_setup_line: 0,
            tracks: Vec::new(),
            installed_tracks: Vec::new(),
            open_tracks: Vec::new(),
            track_index: 0,
            hour_index: 2,
            frames: 0,
            progress_cursor: 0,
            progress_animation: ProgressAnimation::default(),
            track_animation: TrackAnimation::default(),
            select_track_demo: Default::default(),
            record_track: 2,
            record_column: 0,
            record_line: 0,
            record_animation: RecordAnimation::default(),
            track_records: std::collections::HashMap::new(),
            sound_lists: SoundLists::default(),
            waiting_key: None,
            pending_language: 0,
            writing_name: false,
            save_name: None,
            new_game_name: String::new(),
            player_name: String::new(),
            replay_mode: ReplayMode::default(),
            list_replays: Vec::new(),
            replay_to_keep: false,
            telemetry: TelemetryData::default(),
            telemetry_state: TelemetryState::default(),
            n24h_result: Vec::new(),
            cup: CupCycle::default(),
            stopped_101e28ec: 0.0,
            skip_1024eec8: false,
        }
    }
}

impl Menus {
    /// The menus on screen 0, with the new profile already started (the two offers in both careers:
    /// [`Championship::profile_start`]).
    pub fn new() -> Self {
        let mut m = Self::default();
        m.campaign.profile_start(&mut m.game.attract_prng);
        m
    }

    /// The block of the current screen.
    pub fn block(&self) -> &ScreenBlock {
        &self.blocks[self.screen as usize]
    }

    /// The block of the current screen (mutable).
    pub fn mut_block(&mut self) -> &mut ScreenBlock {
        let e = self.screen as usize;
        &mut self.blocks[e]
    }

    /// The description of the current screen.
    pub fn description(&self) -> &'static DescribedScreen {
        &SCREENS[self.screen as usize]
    }

    /// The page of screen 11 (`0` = *Select Car*, `1` = *Car Setup*).
    pub fn page(&self) -> i32 {
        self.block().sub_state
    }

    /// The car shown on screen 11 (`DAT_101ee704`): the one at the list position; without a list,
    /// the player's car.
    pub fn shown_car(&self) -> u32 {
        if self.screen == VIEW_CAR {
            return self.campaign.view_team as u32;
        }
        if self.screen == CAR_SETUP_17 {
            return self.view_team_24h as u32;
        }
        if self.screen == CAR_SETUP_7 {
            return self.car_setup_7_car().number; // `crate::car_setup_7`
        }
        // Page 2 of screen 4 (*New Car Available*) shows the car won.
        if self.screen == CAR_SETUP && self.page() == 2 && self.cup.new_car != 0 {
            return self.cup.new_car;
        }
        self.select_cars
            .get(self.car_position)
            .copied()
            .unwrap_or(self.game.player_car)
    }

    /// The navigable items of the current screen. For screens with dynamic lists (9, 12, 20, 22…)
    /// they are built here from the state.
    pub fn items(&self) -> Vec<Item> {
        match self.screen {
            EMAIL_LIST => (0..self.campaign.emails.len())
                .map(|i| Item {
                    label: Label::EmailSubject(i),
                    action: Action::ChooseEmail(i),
                })
                .collect(),
            EMAIL if self.campaign.region == REGION_LE_MANS => self
                .campaign
                .current_email()
                .map(|e| match e.class {
                    CLASS_BEM_COMING_LE_MANS => ITEMS_EMAIL_CONTINUE_LE_MANS.to_vec(),
                    _ => ITEMS_EMAIL_OFFER_LE_MANS.to_vec(),
                })
                .unwrap_or_default(),
            EMAIL => self
                .campaign
                .current_email()
                .map(|e| email_options(e.class).to_vec())
                .unwrap_or_default(),
            VIDEO_DETAIL if self.options.install => ITEMS_VIDEO_DETAIL_WITH_INSTALL.to_vec(),
            CONTROLLER_OPTIONS => match self.options.active_device() {
                MapDevice::SteeringWheel => ITEMS_CONTROLLER_OPTIONS_WITH_STEERING_WHEEL.to_vec(),
                MapDevice::Controller => ITEMS_CONTROLLER_OPTIONS_WITH_CONTROLLER.to_vec(),
                // Without any device next to the keyboard, the controller names are the original's
                // list.
                MapDevice::Keyboard if !self.options.controls.is_empty() && !self.options.controller_to_side => {
                    CONTROLLER_ITEMS_OPTIONS.to_vec()
                }
                MapDevice::Keyboard => ITEMS_CONTROLLER_OPTIONS_WITH_KEYBOARD.to_vec(),
            },
            SOUND_OPTIONS if self.sound_lists.music_origin == 0 => {
                ITEMS_SOUND_OPTIONS_WITH_READER.to_vec()
            }
            TIME_ATTACK_CHALLENGE => self.items_10(),
            CUP_CENTER => self.items_24(),
            SAVE_GAME_LIST => self.save_items(),
            REPLAYS => self.replay_items(),
            SELECT_MODE => self.select_mode_items(),
            CHAMPIONSHIP => {
                let [s, e, _] = &self.campaign.careers;
                championship_items(s.player_team != 0, e.player_team != 0)
            }
            CHAMPIONSHIP_SEASON if self.campaign.has_elapsing_season() => {
                let mut v = CHAMPIONSHIP_ITEMS_SEASON.to_vec();
                v[0].label = Label::Fixed("Race");
                v
            }
            NEXT_RACE if self.n3_lap_qualifying => {
                let mut v = NEXT_RACE_ITEMS.to_vec();
                v[0].label = Label::Fixed("Qualify (3 Laps)");
                v
            }
            LE_MANS_TRACK => {
                let mut v = ITEMS_LE_MANS_TRACK.to_vec();
                if self.the_3_lap_qualifying_le_mans {
                    v[0].label = Label::Fixed("Qualify (3 Laps)");
                }
                v[2].label = Label::Fixed(LABELS_DURATION_LE_MANS[self.duration_le_mans.min(4)]);
                v
            }
            _ => self.description().items.to_vec(),
        }
    }

    /// Screen 28 came from the Championship (`DAT_101e29a0 == 0x2a || 0xc`, `FUN_1003f130`): from
    /// 42, or from the original's 12, which here is the open e-mail (12) **or the list** (9) outside
    /// the 24 Hours (the 24 h list is `DAT_101e29a0 == 9`, handled like the main menu).
    fn select_mode_from_championship(&self) -> bool {
        matches!(self.previous, CHAMPIONSHIP | EMAIL)
            || (self.previous == EMAIL_LIST && self.campaign.region != REGION_LE_MANS)
    }

    /// The items of screen 28 (constructor `FUN_1003f650`, drawing `FUN_1003f130`): *Amateur*,
    /// *Professional*, the *Load* items and the exit: *Back* (to 42) when coming from the
    /// Championship, otherwise *Main Menu*. The original (`FUN_1003ee80`, `0x1003f00e`) picks the
    /// *Back* target by comparing the translated label with the English `"Back"` (`DAT_1008f054`),
    /// so only English returns to 42; here it always does.
    fn select_mode_items(&self) -> Vec<Item> {
        let output = if self.select_mode_from_championship() {
            item("Back", Action::Screen(CHAMPIONSHIP))
        } else {
            item("Main Menu", Action::Screen(MAIN_MENU))
        };
        let mut v = vec![
            item("Amateur", Action::ModeLeMans(0)),
            item("Professional", Action::ModeLeMans(1)),
        ];
        if !self.select_mode_from_championship() {
            for mode in 0..2u8 {
                if self.snapshots_le_mans[mode as usize] {
                    v.push(Item {
                        label: Label::LoadLeMans(mode),
                        action: Action::LoadLeMans(mode),
                    });
                }
            }
        }
        v.push(output);
        v
    }

    fn save_items(&self) -> Vec<Item> {
        let n = self.saved_games.len().min(SAVE_MAXIMUM);
        let mut v: Vec<Item> = (0..n)
            .map(|i| Item {
                label: Label::SavedGame(i),
                action: Action::WithoutAction,
            })
            .collect();
        if self.save_mode == Some(SaveMode::Save) && n < SAVE_MAXIMUM {
            v.push(Item {
                label: Label::Fixed("Empty"),
                action: Action::WithoutAction,
            });
        }
        v.push(Item {
            label: Label::Fixed("Back"),
            action: Action::ReturnToPrevious,
        });
        v
    }

    /// The text of an item.
    pub fn item_text(&self, item: &Item) -> String {
        match item.label {
            Label::Fixed(s) => s.to_string(),
            Label::SavedGame(i) => self.saved_games.get(i).cloned().unwrap_or_default(),
            Label::Replay(i) => self.list_replays.get(i).cloned().unwrap_or_default(),
            Label::Cup(k) => self.cup_text(k),
            Label::LoadLeMans(mode) => {
                let base = if mode == 0 {
                    "Load Amateur Le Mans"
                } else {
                    "Load Pro Le Mans"
                };
                // `DAT_1024eeb4`: the name of the current save.
                let name = self.current_save_name.trim();
                if name.is_empty() || name.eq_ignore_ascii_case("default") {
                    base.to_string()
                } else {
                    format!("{base} - {name}")
                }
            }
            Label::SelectTrackHour => {
                let names = ["Midnight", "Sunrise", "Midday", "Sunset"];
                format!("Time - {}", names[(self.hour_index as usize).min(3)])
            }
            Label::SelectTrackPits => match self.current_pits() {
                Pits::TurnedOff => "Pits Off",
                Pits::Amateur => "Amateur",
                Pits::Professional => "Professional",
            }
            .to_string(),
            Label::EmailSubject(i) => self
                .campaign
                .emails
                .get(i)
                .map(|e| e.subject.clone())
                .unwrap_or_default(),
            Label::Control(l) => self.control_line_text(l),
            Label::Sound(l) => self.sound_line_text(l),
            Label::Detail(i) => VIDEO_DETAIL_LABEL
                .get(i)
                .map(|op| format!("{} {}", op.name, self.options.detail.text(i)))
                .unwrap_or_default(),
            Label::Key(i) => format!(
                "{} - {}",
                ACTION_NAMES[i],
                binding_name(self.options.key_map().bindings[i])
            ),
            Label::Adapter => self
                .options
                .adapters
                .get(self.options.adapter)
                .cloned()
                .unwrap_or_else(|| "Adapter".to_string()),
            Label::Mode => {
                let r = self.options.resolution();
                format!("{}x{}x{}", r.width, r.height, MODE_BITS)
            }
            Label::DisplayMode => format!("Display Mode - {}", self.options.display_mode.text()),
        }
    }

    /// The text of a line of screen 2 (constructor `FUN_1002d8d0`). Without a device on entry,
    /// lines 2..6 are `"<name>: Unavailable"`.
    pub fn sound_line_text(&self, l: SoundLine) -> String {
        let s = &self.options.sound;
        let ls = &self.sound_lists;
        let unavailable = |name: &str| format!("{name}: Unavailable");
        let bar = |name: &str| {
            if ls.with_device {
                name.to_string()
            } else {
                unavailable(name)
            }
        };
        match l {
            SoundLine::Device if !ls.with_device => "No Sound Available".into(),
            SoundLine::Device => s
                .devices
                .get(ls.device)
                .map(|d| d.name.clone())
                .unwrap_or_default(),
            SoundLine::Som3d if !ls.with_3d => "3D Sound Unavailable".into(),
            SoundLine::Som3d if ls.som3d == 0 => "3D Sound On".into(),
            SoundLine::Som3d => "3D Sound Off".into(),
            SoundLine::SoundVolume => bar("Sound Vol"),
            SoundLine::MusicVolume => bar("Music Vol"),
            SoundLine::CommentaryVolume => bar("Commentary Vol"),
            SoundLine::Channels if !ls.with_device => unavailable("Channels"),
            SoundLine::Channels => match ls.channels {
                0..=3 => format!("Channels - {}", 8u32 << ls.channels),
                4 => "Channels - Unlimited".into(),
                // Outside the list the original shows garbage; here a "?".
                _ => "Channels - ?".into(),
            },
            SoundLine::Speakers if !ls.with_device => unavailable("Stereo"),
            SoundLine::Speakers => SPEAKERS[ls.speakers.min(4)].into(),
            SoundLine::MusicOrigin => format!(
                "Music Source - {}",
                MusicOrigin::from_index(ls.music_origin).text_en()
            ),
            SoundLine::CdReader => format!(
                "CD Drive - {}",
                s.cd_reader.as_deref().unwrap_or("Automatic")
            ),
            SoundLine::MusicPause => format!(
                "Pause Music - {}",
                if s.music_pause { "On" } else { "Off" }
            ),
        }
    }

    /// The bar value of an item (0.0..1.0), or `None` if it is not a bar: lines 2/3/4 of screen 2
    /// and the 4 bars of screen 37.
    pub fn item_bar(&self, item: &Item) -> Option<f32> {
        let s = &self.options.sound;
        match item.label {
            Label::Sound(_) if !self.sound_lists.with_device => None,
            Label::Sound(SoundLine::SoundVolume) => Some(s.sound_volume),
            Label::Sound(SoundLine::MusicVolume) => Some(s.music_volume),
            Label::Sound(SoundLine::CommentaryVolume) => Some(s.commentary_volume),
            _ => None,
        }
    }

    /// The text of a line of screens 3/37 (constructors `FUN_1002f510` and `FUN_1002ec10`). The
    /// bars of 37 also show the value from 0 to 100.
    pub fn control_line_text(&self, l: ControlLine) -> String {
        let c = self.options.edited_map();
        let bar = |name: &str, v| {
            format!("{name}  {}", n0_100_calibration(l, v).unwrap_or_default())
        };
        match l {
            ControlLine::ActiveDevice => {
                let name = match self.options.active_device() {
                    MapDevice::Keyboard => "Keyboard",
                    MapDevice::Controller => "Gamepad",
                    MapDevice::SteeringWheel => "Wheel",
                };
                format!("Controller Type - {name}")
            }
            ControlLine::Controller => self
                .options
                .controls
                .get(self.options.controller)
                .cloned()
                .unwrap_or_default(),
            ControlLine::Calibrate if c.analog => "Calibrate Controller".into(),
            ControlLine::Calibrate => "Calibrate Unavailable".into(),
            ControlLine::ForceFeedback if !self.options.available_ffb => {
                "Force Feedback Unavailable".into()
            }
            ControlLine::ForceFeedback if c.ffb_on => "Force Feedback On".into(),
            ControlLine::ForceFeedback => "Force Feedback Off".into(),
            ControlLine::SensitivityX => bar("X Sensitivity", c.sens_x),
            ControlLine::SensitivityY => bar("Y Sensitivity", c.sens_y),
            ControlLine::DeadZoneX => bar("X Dead Zone", c.dead_zone_x),
            ControlLine::DeadZoneY => bar("Y Dead Zone", c.dead_zone_y),
        }
    }

    /// The selected control line (screens 3 and 37), if the item is one.
    fn selected_control_line(&self) -> Option<ControlLine> {
        match self.selected_item()?.label {
            Label::Control(l) => Some(l),
            _ => None,
        }
    }

    /// The selected item of the current screen.
    pub fn selected_item(&self) -> Option<Item> {
        self.items().get(self.block().selected).copied()
    }

    /// The layout of the current screen (in original pixels).
    pub fn layout(&self) -> Layout {
        if self.screen == MAIN_MENU {
            MAIN_MENU_LAYOUT
        } else if self.screen == TIME_ATTACK_TRACK {
            // Screen 26 draws the list lower, below the carousel: `FUN_1000d8c0(0x15e)`.
            Layout {
                list: [320.0, 350.0],
                ..LAYOUT_PATTERN
            }
        } else {
            LAYOUT_PATTERN
        }
    }

    /// The `.avi` the current screen plays, with its condition resolved (table
    /// [`frontend_flows::AVI_PER_SCREEN`]). Screens 29/34/35 have their own rule.
    pub fn screen_video(&self, screen: u8) -> Option<String> {
        match screen {
            // The trophies (`crate::trophies`): 34 and 35 only play with a team / victory / class.
            CHALLENGE_TROPHY | SPRINT_TROPHY | TROPHY_LE_MANS => self.trophy_video(screen),
            // The flag video is that of the pending language (`0x10046be4`, `flag%d.avi`).
            PLAYER_NAME => Some(format!("flag{}.avi", self.pending_language)),
            SELECT_CAR | CAR_SETUP | VIEW_CAR | CAR_SETUP_17 | CAR_SETUP_7 => {
                Some(format!("{}.avi", self.shown_car()))
            }
            _ => frontend_flows::AVI_PER_SCREEN
                .iter()
                .find(|v| v.screen == screen)
                .map(|v| {
                    if v.file.contains('%') {
                        format!("{}.avi", self.game.player_car)
                    } else {
                        v.file.to_string()
                    }
                }),
        }
    }

    // --- navigation ---

    /// Goes to a screen: what the original does by writing `DAT_101f9930`. Like `FUN_10028050`, it
    /// restarts the screen (sub-state 0), runs its constructor and plays the sound.
    pub fn go_to(&mut self, destination: u8) -> Vec<Request> {
        let mut requests = Vec::new();
        if destination as usize >= SCREEN_NUMBER {
            return requests;
        }
        let vinha = self.screen;
        // Between the inbox (9) and the open e-mail (12) the original does not change
        // `DAT_101e29a0`: Escape on 9 goes back to whoever opened the inbox (42 or 13).
        let between_9_and_12 = matches!(
            (vinha, destination),
            (EMAIL_LIST, EMAIL) | (EMAIL, EMAIL_LIST)
        );
        if !between_9_and_12 {
            self.previous = vinha;
        }
        if matches!(vinha, EMAIL_LIST | EMAIL) && !matches!(destination, EMAIL_LIST | EMAIL | VIEW_CAR) {
            self.email_from_telemetry = false;
        }
        self.screen = destination;
        if destination == CHAMPIONSHIP {
            println!("{}", self.campaign.summary());
        }
        {
            let b = &mut self.blocks[destination as usize];
            b.sub_state = 0;
            b.confirmation = false;
        }
        if destination == MAIN_MENU && (vinha == CHAMPIONSHIP_SEASON || vinha == SAVE_GAME_LIST) {
            let b = &mut self.blocks[MAIN_MENU as usize];
            b.selected = 0;
            b.sub_state = 0;
        }
        if destination == CHAMPIONSHIP_SEASON {
            // The drawing `FUN_10051370`, on entry: counts the unread e-mails of the active career
            // ONCE (`DAT_101e2fa4`) and, if there are any, selects *View E-mails*.
            self.by_read_from_13 = self.campaign.emails.iter().filter(|e| !e.read).count();
            if self.by_read_from_13 > 0 {
                self.blocks[destination as usize].selected = 1;
            }
            // And, only in Endurance (`DAT_1021f200 == 1`): `+0x20e60 = DAT_102106f0[DAT_1023e338]`
            // (the table `0x102106c0[round + 12]`, the round's `Round::e60`) and `FUN_10025600`,
            // which puts in `+0x20e64` the tyres that this rain asks for ([`rain_tires`]).
            if self.campaign.region == 1 {
                let e60 = self.campaign.current_round().e60;
                self.game.rain_20e60 = e60;
                let chosen = self.game.adjustments.tires as u32;
                self.game.adjustments.tires = Tires::ALL[rain_tires(chosen, e60) as usize];
            }
        }
        if destination == CHAMPIONSHIP {
            self.hold_selection_42();
        }
        if destination == NEXT_RACE {
            // The drawing `FUN_10051c60`, on entry, selects *Car Setup* (`DAT_101f7b04 = 2`).
            self.blocks[destination as usize].selected = 2;
            // It also writes the weather of the round to the shared field `+0x20e4c`
            // (`0x10051c60`).
            self.game.weather = u32::from(self.campaign.current_round().weather);
        }
        if destination == LE_MANS_TRACK {
            // The drawing `FUN_10053ae0`, on entry, selects *Car Setup* (`0x10053b30`).
            self.blocks[destination as usize].selected = 3;
        }
        if destination == SAVE_GAME_NAME {
            // `FUN_10045fc0`, first frame: `strcpy(DAT_101e2d84, DAT_1021f1e0)`, `DAT_101e2d64 = 0`.
            self.new_game_name = self.player_name.chars().take(15).collect();
        }
        if destination == SAVE_GAME_LIST {
            // Constructor `FUN_10045cc0` selects the first one (`DAT_101f4774 = 0`).
            self.blocks[destination as usize].selected = 0;
            self.save_name = None;
            // The drawing of 20 reads the folder again on entry.
            self.save_header = None;
            requests.push(Request::ReadGames);
        }
        if destination == REPLAYS {
            // The first drawn frame of 22 (`FUN_1003fe50`): clears the edition (`DAT_101e2cec`,
            // `DAT_101f4ca8`, `DAT_101e2ce8`, `DAT_101ed2e0`) and reads the folder.
            self.blocks[destination as usize].selected = 0;
            self.save_name = None;
            self.list_replays.clear();
            self.replay_to_keep = false;
            requests.push(Request::ReadReplays(self.replay_mode));
        }
        if destination == MAIN_MENU {
            // `DrawMainMenu`, on entry, closes the box and sets `DAT_101e2e1c = 0`.
            self.box_ = None;
            self.box_highlight = false;
        }
        if destination == CALIBRATION {
            // The drawing of 37 (`FUN_1002ea50`), on entry, raises the dead zones to `0x28`.
            let c = self.options.edited_map_mut();
            c.dead_zone_x = c.dead_zone_x.max(MINIMUM_CALIBRATION);
            c.dead_zone_y = c.dead_zone_y.max(MINIMUM_CALIBRATION);
        }
        if destination == SELECT_TRACK {
            // The first drawn frame of 18 (`FUN_1003d1c0`): no turn, the name at 255 and the masks
            // starting; the stored track, if it is not in the list, is replaced by the first.
            self.track_animation = TrackAnimation::default();
            // The list is rebuilt on entry with the available tracks, by number
            // (`0x1003d1e6..0x1003d204`).
            for &n in &self.open_tracks {
                if self.installed_tracks.contains(&n) && !self.tracks.contains(&n) {
                    self.tracks.push(n);
                }
            }
            self.tracks.sort_unstable();
            if let Some(i) = self
                .tracks
                .iter()
                .position(|p| *p == self.game.track_number)
            {
                self.track_index = i;
            } else if !self.tracks.is_empty() {
                self.track_index = self.track_index.min(self.tracks.len() - 1);
                self.game.track_number = self.tracks[self.track_index];
            }
            self.recompute_hour(0);
        }
        if destination == DRIVER_HISTORY_PROGRESS {
            // The drawing of 21 (`FUN_10042150`), on entry, puts the cursor at corner 0 with the
            // animation stopped.
            self.progress_cursor = 0;
            self.progress_animation = ProgressAnimation::default();
        }
        if destination == LAP_RECORDS {
            // The first drawn frame of 38 (`DrawLapRecords`): clears the column and the line, but
            // **not** the animation: its state (`DAT_101ece24`) and angle (`DAT_101e2d50`) are only
            // written by the arrows and by the end of the animation. Leaving (Enter/Esc) half way
            // lets it run on the next entry.
            self.record_column = 0;
            self.record_line = 0;
        }
        if destination == TELEMETRY {
            // The first drawn frame of 33 (`FUN_1004a0a0`): the cursor at 0 and both panels in
            // their initial state (map on the left, profile on the right).
            self.telemetry_state = TelemetryState::default();
        }
        if destination == PLAYER_NAME {
            // The first drawn frame of 36 (`FUN_10046a80`) clears the phase and the name and
            // chooses the initial language. The original reads the Windows locale; here the current
            // language is kept.
            self.writing_name = false;
            // Coming from 44 the name is not asked: the player's name stays.
            if self.previous != OPTIONS {
                self.player_name.clear();
            }
            self.pending_language = self.options.language.min(LANGUAGES.len() as u8 - 1);
        }
        if destination == SOUND_OPTIONS {
            self.build_sound();
        }
        if destination == CAR_SETUP_7 {
            self.enter_in_car_setup_7(); // `crate::car_setup_7`
        }
        if destination == VIEW_CAR || destination == CAR_SETUP_17 {
            // `DrawViewCar` (`0x1004d490`), sub-state 0: page 0 and line 0.
            self.car_setup_line = 0;
        }
        if destination == CAR_SETUP_ADJUSTMENT {
            // The first drawn frame of 27 (`FUN_1004c390`, `DAT_101ef624 == 0`): line 0.
            self.car_setup_line = 0;
        }
        if destination == SELECT_CAR {
            // The first drawn frame of 11 (`FUN_1003b7a0`, sub-state 0): the list (`FUN_1003b310`),
            // page 0, and the car `+0x20e04` if it is in the list (otherwise the first).
            self.select_cars = if self.cup_cars.is_empty() {
                self.models.clone()
            } else {
                arcade_car_list(&self.campaign, &self.cup_cars)
            };
            self.car_position = self
                .select_cars
                .iter()
                .position(|c| *c == self.game.player_car)
                .unwrap_or(0);
            self.car_setup_line = 0;
        }
        if destination == VIDEO_OPTIONS {
            // Constructor `FUN_10030960`: selection 0 and the mode clamped to `0x3f`.
            self.blocks[VIDEO_OPTIONS as usize].selected = 0;
            self.options.mode = self.options.mode.min(MODE_MAXIMUM - 1);
        }
        if destination == VIDEO_DETAIL {
            // Constructor `FUN_1002fce0` (selection 0) and the first drawing (`FUN_1002f920`).
            self.blocks[VIDEO_DETAIL as usize].selected = 0;
            self.apply_detail();
        }
        if destination == SET_KEYS {
            // The drawing of 5 (`FUN_10033990`), on entry, clears the selection and both waits
            // (`0x100339f2`/`0x100339f8`).
            self.blocks[SET_KEYS as usize].selected = 0;
            self.waiting_key = None;
        }
        match destination {
            TIME_ATTACK_CHALLENGE => self.enter_in_10(),
            CAR_SETUP => self.enter_in_4(),
            CUP_CENTER => self.enter_in_24(),
            CHALLENGE_TRACK => self.enter_in_25(),
            TIME_ATTACK_TRACK => self.enter_in_26(),
            _ => {}
        }
        self.hit_index();
        requests.push(Request::Sound(SOUND_CHANGE_FROM_SCREEN));
        requests.push(Request::ChangedFromScreen(destination));
        if let Some(v) = self.screen_video(destination) {
            requests.push(Request::Video(v));
        }
        if destination == CHALLENGE_TROPHY
            || destination == SPRINT_TROPHY
            || destination == TROPHY_LE_MANS
            || destination == SEASON_RESULTS
            || destination == LE_MANS_RESULTS
        {
            requests.push(Request::Sound(RESULT_SOUND));
        }
        if destination == EMAIL_LIST || destination == EMAIL {
            self.campaign.selected = self
                .campaign
                .selected
                .min(self.campaign.emails.len().saturating_sub(1));
            if destination == EMAIL_LIST {
                // The list opens at the selected e-mail (`DAT_1024dcbd`).
                let i = self.campaign.selected;
                self.mut_block().selected = i;
                self.campaign.hit_scroll();
            } else {
                // Opening an e-mail selects the first button (`FUN_1001b200`).
                self.mut_block().selected = 0;
            }
        }
        requests
    }

    /// Shortcut for [`Menus::go_to`] that returns the requests.
    pub fn goes_to(&mut self, destination: u8) -> Vec<Request> {
        self.go_to(destination)
    }

    /// Keeps the list index within the number of items.
    fn hit_index(&mut self) {
        let n = self.items().len();
        let b = self.mut_block();
        if b.selected >= n {
            b.selected = n.saturating_sub(1);
        }
    }

    /// One step of the current screen: reads the input and returns what the host must do. The same
    /// as [`Menus::step_with_keys`] without ←/→ held.
    pub fn run_step(&mut self, input: Input) -> Vec<Request> {
        self.step_with_keys(input, false, false)
    }

    /// A step with the state of the held arrows. `input` is one event per press and moves the
    /// lists; `left` and `right` tell whether the arrows are held, for the continuous bars.
    pub fn step_with_keys(
        &mut self,
        input: Input,
        left: bool,
        right: bool,
    ) -> Vec<Request> {
        self.frames += 1;
        self.campaign.language = self.options.language;
        let mut p = Vec::new();
        // The *End of Season* loop runs nothing else: only Esc cuts it.
        if self.end_of_season_notice.is_some() {
            if input == Input::Return {
                p.extend(self.close_end_of_season_notice());
            }
            return p;
        }
        if self.box_.is_some() {
            self.handle_box(input, &mut p);
            return p;
        }
        // With a message on screen the menu does not read the input (`FUN_1001aa00` returns at once
        // with `DAT_101e294c != 0`).
        if self.message.is_some() {
            return p;
        }
        match self.screen {
            SELECT_CAR => self.select_car_screen(input, &mut p),
            VIEW_CAR | CAR_SETUP_17 => self.view_car_screen(input, &mut p),
            CAR_SETUP_7 => self.car_setup_7_screen(input, &mut p),
            SELECT_TRACK => self.select_track_screen(input, &mut p),
            CHAMPIONSHIP => self.championship_screen(input, &mut p),
            NEXT_RACE => self.next_race_screen(input, &mut p),
            LE_MANS_TRACK => self.screen_le_mans_track(input, &mut p),
            CAR_SETUP_ADJUSTMENT => self.car_setup_27_screen(input, (left, right), &mut p),
            STANDINGS => self.standings_screen(input, &mut p),
            SEASON_RESULTS => self.season_result_screen(input, &mut p),
            LE_MANS_RESULTS => self.le_man_result_screen(input, &mut p),
            EMAIL_LIST => self.email_list_screen(input, &mut p),
            EMAIL => self.email_screen(input, &mut p),
            TIME_ATTACK_CHALLENGE => self.screen_10(input, &mut p),
            CAR_SETUP => self.screen_4(input, &mut p),
            TIME_ATTACK_TRACK => self.screen_26(input, &mut p),
            VIDEO_OPTIONS => self.video_options_screen(input, &mut p),
            VIDEO_DETAIL => self.video_detail_screen(input, &mut p),
            SOUND_OPTIONS => self.sound_options_screen(input, (left, right), &mut p),
            CONTROLLER_OPTIONS => self.controller_options_screen(input, &mut p),
            CALIBRATION => self.calibration_screen(input, &mut p),
            DRIVER_HISTORY_PROGRESS => self.progress_screen(input, &mut p),
            LAP_RECORDS => self.lap_record_screen(input, &mut p),
            SET_KEYS => self.screen_of_sets_keys(input, &mut p),
            PLAYER_NAME => self.name_screen(input, &mut p),
            SAVE_GAME_LIST => self.save_screen(input, &mut p),
            REPLAYS => self.replay_screen(input, &mut p),
            TELEMETRY => {
                // `FUN_1001aa00` repeats held ←/→ every 0.1 s (the delay of the *Back* item,
                // `DAT_101f1164`), left first; a tap moves at once.
                let repeat = input == Input::Nothing
                    && self.telemetry_state.arrow_time >= TELEMETRY_ARROW_DELAY;
                let e = match (repeat, left, right) {
                    (true, true, _) => Input::Left,
                    (true, false, true) => Input::Right,
                    _ => input,
                };
                self.telemetry_screen(e, &mut p);
            }
            crate::select_track_demo::SELECT_TRACK_DEMO => {
                self.demo_select_track_screen(input, &mut p)
            }
            CHALLENGE_TROPHY | SPRINT_TROPHY | TROPHY_LE_MANS => {
                self.trophy_screen(input, &mut p)
            }
            _ => self.navigate_list(input, &mut p),
        }
        p
    }

    /// The generic navigation (`FUN_1001aa00`):
    ///
    /// - ↑/↓ stop at the ends (no wrap) and play sound `0xc` only when they move (on screens 9/12
    ///   the sound is different: [`Menus::mail_key_sound`]);
    /// - Enter confirms the selected item;
    /// - Escape chooses the last item and plays `0xb`.
    fn navigate_list(&mut self, e: Input, p: &mut Vec<Request>) {
        let n = self.items().len();
        match e {
            // On screens 9/12 the sound already played on entry ([`Menus::mail_key_sound`]).
            Input::Top => {
                let mail = matches!(self.screen, EMAIL_LIST | EMAIL);
                let b = self.mut_block();
                if b.selected > 0 {
                    b.selected -= 1;
                    if !mail {
                        p.push(Request::Sound(MOVE_SOUND));
                    }
                }
            }
            Input::Low => {
                let mail = matches!(self.screen, EMAIL_LIST | EMAIL);
                let b = self.mut_block();
                if b.selected + 1 < n {
                    b.selected += 1;
                    if !mail {
                        p.push(Request::Sound(MOVE_SOUND));
                    }
                }
            }
            Input::Confirm => {
                let Some(item) = self.selected_item() else {
                    return;
                };
                self.execute(item.action, p);
            }
            Input::Return => match self.screen {
                EMAIL_LIST | EMAIL => {}
                _ if n == 0 => self.lap(p),
                _ => self.choose_last(p),
            },
            _ => {}
        }
    }

    /// Runs the action of an item.
    fn execute(&mut self, action: Action, p: &mut Vec<Request>) {
        match action {
            Action::Screen(d) => {
                if d == SELECT_MODE && self.screen == MAIN_MENU {
                    self.campaign.open_le_mans(&mut self.game.attract_prng);
                }
                p.extend(self.go_to(d));
            }
            Action::ReturnToPrevious => {
                let a = self.previous;
                p.extend(self.go_to(a));
            }
            Action::OpenRace => self.open_door(RaceOrigin::SelectTrack, p),
            Action::OpenChampionshipRace => self.open_championship_race(p),
            Action::OpenRaceLeMans => {
                let ticks = DURATIONS_LE_MANS[self.duration_le_mans.min(4)];
                // `FUN_10024160`: first the grid of 24, then the tail.
                self.mount_24h_grid(false);
                self.open_door(RaceOrigin::LeMans { ticks }, p);
            }
            Action::ModeLeMans(mode) => {
                // `FUN_1003ee80`: `+0x20e5c` always (`0x1003ef30`/`0x1003efbf`); `DAT_1024de40`
                // only on the way to screen 9.
                // Improvement (autosave): with a 24 Hours race saved midway (`<save>.lma`/`.lmp`,
                // the *Load … Le Mans* the screen shows), *Amateur* or *Professional* resume it,
                // like *Load*, instead of starting another. The original always started a new one.
                if !self.select_mode_from_championship() && self.snapshots_le_mans[usize::from(mode.min(1))] {
                    p.push(Request::ResumeLeMans(mode));
                    return;
                }
                self.game.mode_le_mans = u32::from(mode);
                // Improvement (with the autosave): the save in use stays. The original
                // (`0x1003eeb0`/`0x1003ef3f`), with the main menu on the first item (*Le Mans*),
                // set the save name to `"default"`, and the autosave would then write `default.sav`
                // instead of the loaded save.
                if self.select_mode_from_championship() {
                    // `FUN_1003ee80` cases 0 (`0x1003eeeb`) and 1 (`0x1003ef7b`): `DAT_1023e4b8`
                    // (the `DAT_1022eb30` of Endurance) becomes 0/1 and a new Endurance season
                    // starts.
                    let k = &mut self.campaign.careers[1];
                    let change = match mode {
                        0 => k.mode_eb30 == 1,
                        _ => k.mode_eb30 == 0,
                    };
                    if change {
                        k.mode_eb30 = u32::from(mode != 0);
                        let r = self.campaign.region;
                        self.campaign.new_season(r, &mut self.game.attract_prng);
                        println!("screen 28: DAT_1023e4b8 = {} and new season (region {r})", mode != 0);
                    }
                    // `DAT_101f9930 = 0xc` with `DAT_101ef624 = 0`: 12 is entered again and opens
                    // on the list (`DrawMailScreen`: `DAT_101e2e8c == 0` -> `DAT_101e3841 = 1`).
                    p.extend(self.go_to(EMAIL_LIST));
                    self.previous = SELECT_MODE;
                } else {
                    self.game.mode_le_mans_1024de40 = u32::from(mode);
                    // The same address is `+0x184` of the trailer of region 2: it goes into the
                    // `.sav`.
                    self.campaign.careers[usize::from(REGION_LE_MANS)].mode_eb30 = u32::from(mode);
                    p.extend(self.go_to(EMAIL_LIST));
                }
            }
            Action::LoadLeMans(mode) => {
                p.push(Request::ResumeLeMans(mode));
            }
            Action::ConfirmOutput => {
                if self.screen != MENU_ATRATIVO {
                    self.box_highlight = false;
                }
                self.box_ = Some(Box::output(self.box_highlight));
                p.push(Request::Sound(SOUND_CHANGE_FROM_SCREEN));
            }
            Action::SignTeam => {
                self.box_ = Some(Box::sign());
            }
            Action::ChooseEmail(i) => self.open_email(i, p),
            Action::NewSeason(region) => {
                // `FUN_1004c660`: with an empty career (Endurance `DAT_1023e33c == 0`, Sprint
                // `DAT_1022e9b4 == 0`; cases 0/1) it only sets `DAT_1021f200`; `FUN_100201c0` runs
                // only for an existing one.
                let r = region.min(1);
                if self.campaign.careers[r as usize].player_team != 0 {
                    self.campaign.new_season(r, &mut self.game.attract_prng);
                } else {
                    self.campaign.region = r;
                    // Cases 0/1 with an empty career: after `DAT_1021f200`,
                    // `FUN_10020640(DAT_10071d50, 0x51)`, `(DAT_10071d48, 0x50)` and
                    // `(DAT_10071d40, 0x14)` for each flag `e1c4/c8/cc` that is set, in the inbox
                    // that becomes active (the function never repeats an e-mail and only spends the
                    // `rand()` when it adds one).
                    let extra = self.campaign.extra_offers;
                    for (&set, &(class, team, _)) in extra.iter().zip(NEW_SEASON_EXTRA_OFFERS.iter()) {
                        if set {
                            self.campaign.put_career_email(class, team, &mut self.game.attract_prng);
                        }
                    }
                }
                println!(
                    "frontend: new season (region {region}), {} e-mails {:?}",
                    self.campaign.emails.len(),
                    self.campaign
                        .emails
                        .iter()
                        .map(|e| (e.team, e.subject.as_str()))
                        .collect::<Vec<_>>()
                );
                // `FUN_1004c660` (update of 42): *New Endurance* → `DAT_101f9930 = 0x1c` (28), *New
                // Sprint* → `0xc` (12). 12 is entered again (`DAT_101ef624 = 0`) and opens on the
                // **list** (`DrawMailScreen`: `DAT_101e2e8c == 0` -> `DAT_101e3841 = 1`): in the
                // rewrite, screen 9.
                p.extend(self.go_to(if region >= 1 { SELECT_MODE } else { EMAIL_LIST }));
            }
            Action::ContinueSeason(region) => {
                // `FUN_1004c660`, *Continue*: `DAT_1021f200` = career, destination `DAT_101f9930 =
                // 0xd`, `DAT_1021f201` (stage) = the team's class.
                self.campaign.region = region.min(1);
                let team =
                    self.campaign.careers[usize::from(self.campaign.region)].player_team;
                if team != 0 {
                    self.campaign.stage = Championship::team_class(team);
                }
                p.extend(self.go_to(CHAMPIONSHIP_SEASON));
            }
            Action::ScreenWithPrevious { screen, previous } => {
                p.extend(self.go_to(screen));
                self.previous = previous;
            }
            Action::SetMap(device) => {
                self.options.setting = device;
                p.extend(self.go_to(SET_KEYS));
            }
            Action::Calibrate => {
                if self.options.edited_map().analog {
                    p.extend(self.go_to(CALIBRATION));
                }
            }
            Action::OpenSave(mode) => {
                self.save_mode = Some(mode);
                p.push(Request::SaveMenu(mode));
                p.extend(self.go_to(SAVE_GAME_LIST));
                self.previous = SAVE_GAME_NAME;
            }
            Action::OpenSaveWith { mode, previous } => {
                self.save_mode = Some(mode);
                p.push(Request::SaveMenu(mode));
                p.extend(self.go_to(SAVE_GAME_LIST));
                self.previous = previous;
            }
            Action::ReturnFromNextRace => {
                let d = if self.previous == CAR_SETUP_ADJUSTMENT {
                    CHAMPIONSHIP
                } else {
                    self.previous
                };
                p.extend(self.go_to(d));
            }
            Action::Cup { time_attack } => {
                self.game.time_attack = time_attack;
                p.extend(self.go_to(TIME_ATTACK_CHALLENGE));
            }
            Action::ChooseCup(slot) => self.choose_cup(slot, p),
            Action::CupRace => self.cup_race(p),
            Action::OpenCupRace => self.open_cup_race(p),
            Action::WithoutAction => {}
            Action::LapRecords(track) => {
                self.record_track = track;
                p.extend(self.go_to(LAP_RECORDS));
            }
            Action::ChangeName => {
                self.save_name = Some(self.player_name.chars().take(15).collect());
            }
            Action::NewGame => {
                self.box_ = Some(Box {
                    action: BoxAction::NewGame,
                    affirmative: false,
                    second: false,
                });
            }
        }
    }

    /// Goes back to the previous screen (Escape).
    fn lap(&mut self, p: &mut Vec<Request>) {
        let a = self.previous;
        p.extend(self.go_to(a));
    }

    /// Opens the race gate from `origin` (writes the fields and then `+0x1c = 3`).
    pub fn open_door(&mut self, origin: RaceOrigin, p: &mut Vec<Request>) {
        // `FUN_1001c720` opens the 10 gates of these paths (`0x1001f574`, `0x100223f3`,
        // `0x10024162`, `0x1004d1da`, `0x10054464`, `0x1003ce3c` and the 4 car codes); not the demo
        // nor *Load … Le Mans* (`FUN_1003eb20`).
        if !self.game.atrativo && origin != RaceOrigin::ResumeLeMans {
            self.campaign.saved_tuning = self.game.player_tuning();
        }
        self.game.open_race(origin);
        if matches!(origin, RaceOrigin::SelectTrack) {
            // The end of `FUN_1003cd40` puts the *Time* line back in `+0x20e58` (the `= 0` of
            // Enter does not stay).
            self.game.fields.e58 = self.hour_index;
        }
        if self.game.session_kind == 0 {
            // `frontend_exit` → `FUN_10024cf0` → `FUN_10024860` draws the sky index in **every**
            // type 0 session: *Select Track*, the car codes (*Time* line 0, *Midnight*, with the
            // hour at 14:00) and the *Test Car* of screens 14/17 (*Time* line 2, *Midday*, weather
            // 0: the table at indices `0x13..0x16`, skies 1..4; the gate's `+0x20c44 = 1` does not
            // stay).
            let e58 = self.game.fields.e58;
            let (weather, track) = (self.game.weather, self.game.track_number);
            let prng = &mut self.game.attract_prng;
            self.game.fields.c44 = practice_sky_index(weather, e58, track, || prng.rand() as i32);
        }
        p.push(Request::Sound(SOUND_CHANGE_FROM_SCREEN));
        p.push(Request::OpenRace);
    }

    /// The answer to [`Request::ResumeLeMans`]: the bytes of the file. Without it (or without a
    /// valid header) screen 28 stays as it was.
    pub fn resumed_le_mans(&mut self, data: Option<&[u8]>) -> Vec<Request> {
        let mut p = Vec::new();
        if data.is_some_and(|d| self.game.read_race_header(d)) {
            // `DAT_1024dcc4 = +0x20e04`.
            self.campaign.careers[usize::from(REGION_LE_MANS)].player_team =
                self.game.player_car as u8;
            self.open_door(RaceOrigin::ResumeLeMans, &mut p);
        }
        p
    }

    /// The grid of 24 of the 24 Hours (`FUN_10024160` with `qualifying = false`, `FUN_10024430`
    /// with `true`): the draw `FUN_10023dc0` and the starting order. `false` if it cannot be built.
    fn mount_24h_grid(&mut self, qualifying: bool) {
        let player = u32::from(self.campaign.careers[usize::from(REGION_LE_MANS)].player_team);
        if player == 0 {
            println!("24h grid: no team (DAT_1024dcc4 = 0); the grid is not built");
            return;
        }
        let t = u32::from(self.campaign.stage);
        let exist = self.teams_that_exist.clone();
        let exists = |id: u32| u8::try_from(id).is_ok_and(|e| exist.contains(&e));
        let Some(s) =
            crate::attract_24h::draw_grid_24(t, player, exists, &mut self.game.attract_prng)
        else {
            println!("24h grid: not enough teams for 24 (is the car table there?)");
            return;
        };
        let g = if qualifying {
            crate::attract_24h::qualifying_24h_grid(s.ids, player)
        } else {
            Some(crate::attract_24h::race_24h_grid(s.ids, player))
        };
        let Some(g) = g else {
            println!("24h grid: the player {player} is not in the 24 drawn");
            return;
        };
        let n = crate::attract_24h::GRID_CARS;
        self.game.grid.car_number = n as u32;
        self.game.grid.cars = [0; GRID_PLACES];
        self.game.grid.start_order = [0; GRID_PLACES];
        self.game.grid.cars[..n].copy_from_slice(&g.e20c84);
        self.game.grid.start_order[..n].copy_from_slice(&g.e20d44);
        self.game.player_car = player;
        println!(
            "24h grid ({}): order {:?}",
            if qualifying { "qualifying" } else { "race" },
            &g.e20d44
        );
    }

    /// The beginning of `frontend_exit` (`FUN_1001a370`): with the code `makeitpeasy` the pace
    /// factors are halved and `+0x20e44 = 1`.
    pub fn frontend_exit_easy(&mut self) {
        let [e0c, _, e14, e10] = self.game.factors;
        let mut f = [e0c, e10, e14];
        if let Some(e44) = crate::car_codes::apply_easy(self.easy, &mut f) {
            (self.game.factors[0], self.game.factors[3], self.game.factors[2]) = (f[0], f[1], f[2]);
            self.game.fields.e44 = e44 as u32;
        }
    }

    /// The qualifying gate (`+0x1c = 3` at the end of `FUN_10021a70`, screen 40, and of
    /// `FUN_10024430`, screen 16): the fields are already written; `frontend_exit` chooses the sky.
    fn open_qualifying(&mut self, p: &mut Vec<Request>) {
        // `FUN_1001c720` at the start of `FUN_10021a70` (`0x10021a73`) and of `FUN_10024430`
        // (`0x10024432`).
        self.campaign.saved_tuning = self.game.player_tuning();
        self.game.sky_is_24h_rain();
        if matches!(self.game.session_kind, 9 | 10) {
            self.championship_sky();
        }
        self.game.state = Door::Race;
        p.push(Request::OpenRace);
    }

    /// The common end of `FUN_10021a70` and `FUN_100223f0`: the factors ([`championship_factors`])
    /// and `+0x20e5c = DAT_1022eb30[career]` ([`Career::mode_eb30`]).
    fn factors_is_championship_mode(&mut self) {
        let r = self.campaign.current_round();
        let region = self.campaign.region.min(1);
        let round = usize::from(self.campaign.round);
        let endurance_eb30 = self.campaign.careers[1].mode_eb30;
        self.game.factors = championship_factors(region, round, f32::from_bits(r.e18), endurance_eb30);
        self.game.mode_le_mans = self.campaign.career().mode_eb30;
        println!(
            "championship: factors {:?} mode +0x20e5c {} (region {region} round {round})",
            self.game.factors, self.game.mode_le_mans
        );
    }

    /// The branch of sessions 9/3/10/4 of `FUN_10024cf0` (`frontend_exit`): `+0x20c44` from
    /// [`n9_10_sky_index`].
    fn championship_sky(&mut self) {
        let r = self.campaign.current_round();
        let (track, weather) = (self.game.track_number, self.game.weather);
        let e60 = self.game.rain_20e60;
        let prng = &mut self.game.attract_prng;
        let c44 = n9_10_sky_index(track, weather, e60, r.day_time, || prng.rand() as i32);
        if let Some(v) = c44 {
            self.game.fields.c44 = v;
        }
        self.game.frontend_exit_sky = c44;
        println!(
            "frontend_exit: sky of session {} {c44:?} (track {track} weather {weather} e60 {e60} time of day {})",
            self.game.session_kind, r.day_time
        );
    }

    /// The gate from the championship (screen 40, `FUN_10051a30`): track, time and weather come
    /// from the calendar of the round, the grid from the standings.
    pub fn open_championship_race(&mut self, p: &mut Vec<Request>) {
        let round = self.campaign.current_round();
        if round.track != 0 {
            self.game.track_number = round.track;
            self.game.day_hour = round.hour;
            self.game.weather = round.weather as u32;
        }
        // `FUN_100223f0`: `+0x20c80 = n`, `+0x20e04` = the player (`DAT_1022e9b4`), `+0x20c84` =
        // the ids of the round, then the order of the championship race.
        let n = self.campaign.standings.len().min(16);
        let ids: Vec<u32> =
            self.campaign.standings[..n].iter().map(|s| u32::from(s.team_id)).collect();
        let player = u32::from(self.campaign.player_team);
        let (c84, d44) = crate::attract_24h::championship_race_grid(&ids, player);
        self.game.player_car = player;
        self.game.grid.car_number = n as u32;
        self.game.grid.cars[..c84.len()].copy_from_slice(&c84);
        self.game.grid.start_order[..d44.len()].copy_from_slice(&d44);
        println!("championship race grid: order {d44:?}");
        let sprint = self.campaign.region == 0;
        self.open_door(RaceOrigin::NextRace { sprint }, p);
        // `0x10022a4a`: `+0x20e60 = 0x102106c0[round + career·12]`; then `frontend_exit` chooses
        // the sky.
        self.game.rain_20e60 = round.e60;
        // `0x10022770`: the race laps, from the same byte `+0x15` of the round used in qualifying;
        // `+0x20e48` becomes 0 (`0x1002277b`).
        self.game.fields.e44 = round.e44;
        self.game.qualifying_laps = 0;
        // `0x100227a0`: `+0x20e58 = 0x10209a2c[round]`, the `june.ws` condition the race runs (the
        // gate had set it to 0), as in qualifying.
        if round.track != 0 {
            self.game.fields.e58 = round.e58;
        }
        // `+0x20c74` = the career; in the Sprint, `+0x20e68/6c/78` = 0.5/1/1 (the start of the
        // function).
        self.game.players = u32::from(self.campaign.region);
        if sprint {
            self.game.one_player = OnePlayer {
                e78: 1,
                e6c: 1,
                e68: 0.5,
            };
        }
        self.factors_is_championship_mode();
        self.championship_sky();
    }

    // --- the confirmation box ---

    /// The confirmation box (`ProcessConfirmBox`, `0x1001c0e0`):
    /// - ← or → switch the highlight (`DAT_101e2e1c = !DAT_101e2e1c`, `0x1001c2dd`);
    /// - Enter applies the highlighted word;
    /// - Escape closes the box with sound 11.
    fn handle_box(&mut self, e: Input, p: &mut Vec<Request>) {
        let Some(mut box_) = self.box_ else { return };
        let from_output = matches!(
            box_.action,
            BoxAction::ExitFromGame | BoxAction::SaveBeforeOfExit
        );
        match e {
            Input::Left | Input::Right => {
                box_.affirmative = !box_.affirmative;
                self.box_ = Some(box_);
            }
            Input::Confirm => {
                p.push(Request::Sound(SOUND_CHANGE_FROM_SCREEN));
                self.box_highlight = box_.affirmative;
                match (box_.action, box_.affirmative) {
                    (BoxAction::SaveBeforeOfExit, false) => {
                        // "No" to saving: quits without saving.
                        self.box_ = None;
                        self.game.state = Door::Exit;
                        p.push(Request::Exit);
                    }
                    (BoxAction::SkipSeason, sim) => {
                        // `FUN_1004e9f0`: *Yes* → `e9b4 = e9b3`, promise cleared, stage by class
                        // and `FUN_10021840` (the grid), round 0, and the *End of Season* notice
                        // before 13 (Enter confirms, `DAT_1024e70c`: the notice waits); *No* only
                        // closes and goes to 13.
                        self.box_ = None;
                        if sim {
                            let k = self.campaign.mut_career();
                            if let Some(new) = k.promised_team.take() {
                                k.player_team = new;
                            }
                            k.round = 0;
                            let exist = self.teams_that_exist.clone();
                            self.campaign.draw_grid(&exist, &mut self.game.attract_prng);
                            self.open_end_of_season_notice();
                        } else {
                            p.extend(self.go_to(CHAMPIONSHIP_SEASON));
                        }
                    }
                    (_, false) => {
                        // "No" (the default) closes the box.
                        self.box_ = None;
                    }
                    (BoxAction::ExitFromGame, true) => {
                        if self.already_saved {
                            // Already saved in this session: quits now (`+0x1c = -1`).
                            self.box_ = None;
                            self.game.state = Door::Exit;
                            p.push(Request::Exit);
                        } else {
                            // Second window: "Save Game Before Quitting?" (`DAT_101e2e18 = 1`),
                            // with "Yes" still highlighted.
                            box_.action = BoxAction::SaveBeforeOfExit;
                            box_.second = true;
                            self.box_ = Some(box_);
                        }
                    }
                    (BoxAction::SaveBeforeOfExit, true) => {
                        // "Yes" → `DAT_101eca60 = 1` and screen 20 (Save Game).
                        self.box_ = None;
                        self.exit_after_of_save = true;
                        self.save_mode = Some(SaveMode::Save);
                        p.push(Request::SaveMenu(SaveMode::Save));
                        p.extend(self.go_to(SAVE_GAME_LIST));
                    }
                    (BoxAction::NewGame, true) => {
                        // Case 3: `DAT_101e2d64 = 1`, the player's name (*Enter Player Name:*), in
                        // `DAT_101e2d84`: the current name copied on entry to 46, or what was left
                        // from an earlier cancel (*Yes* does not copy it again).
                        self.box_ = None;
                        self.save_name = Some(self.new_game_name.clone());
                    }
                    (BoxAction::Erase, true) => {
                        self.box_ = None;
                        let i = self.block().selected;
                        if let Some(name) = self.saved_games.get(i).cloned() {
                            p.push(Request::EraseNamed(name));
                        }
                    }
                    (BoxAction::Overwrite, true) => {
                        self.box_ = None;
                        self.save_per_top = true;
                        let i = self.block().selected;
                        if let Some(name) = self.saved_games.get(i).cloned() {
                            p.push(Request::SaveAs(name));
                        }
                    }
                    (BoxAction::SignTeam, true)
                        if self.campaign.region == REGION_LE_MANS =>
                    {
                        self.box_ = None;
                        self.campaign.sign_le_mans(&mut self.game.attract_prng);
                        self.game.tires_of_24h_signing();
                        self.already_saved = false;
                        p.extend(self.go_to(EMAIL_LIST));
                        self.previous = SELECT_MODE;
                    }
                    (BoxAction::SignTeam, true) => {
                        self.box_ = None;
                        if self.campaign.sign_team(&mut self.game.attract_prng) {
                            self.campaign.draw_grid(&self.teams_that_exist, &mut self.game.attract_prng);
                        }
                        // Signing changes the career: the next *Quit Game* asks to save again.
                        self.already_saved = false;
                        // `DAT_101f9930 = 0xc`: opens the selected e-mail (*Welcome Aboard!*).
                        p.extend(self.go_to(EMAIL));
                    }
                }
            }
            // "Skip to Next Season?" ignores Escape (`FUN_1004e9f0`): it stays open.
            Input::Return if box_.action == BoxAction::SkipSeason => {}
            // Escape closes (both windows) with sound 11.
            Input::Return => {
                if from_output {
                    p.push(Request::Sound(SOUND_CHANGE_FROM_SCREEN));
                }
                self.box_highlight = box_.affirmative;
                self.box_ = None;
            }
            _ => {
                self.box_ = Some(box_);
            }
        }
    }

    // --- screens with their own logic ---

    /// Screen 11 (Select Car + Car Setup, `FUN_1003b450` + navigation `FUN_1001b470`):
    /// - page 0: ←/→ move in the list without wrap; Enter goes to page 1; Escape goes back;
    /// - page 1: ↑/↓ choose the line, ←/→ switch the option, Enter confirms the car, Escape returns
    ///   to page 0.
    fn select_car_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        let page = self.page();
        match (page, e) {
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
            (_, Input::Left | Input::Right) => self.invert_car_adjustment(),
            (0, Input::Top | Input::Low) => {}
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
            (0, Input::Confirm) => {
                p.push(Request::Sound(ESCAPE_SOUND));
                self.mut_block().sub_state = 1;
            }
            (_, Input::Confirm) => {
                self.game.player_car = self.shown_car();
                if let Some(i) = self
                    .models
                    .iter()
                    .position(|m| *m == self.game.player_car)
                {
                    self.model_index = i;
                }
                p.extend(self.go_to(SELECT_TRACK));
            }
            (0, Input::Return) => p.extend(self.go_to(MAIN_MENU)),
            (_, Input::Return) => {
                p.push(Request::Sound(ESCAPE_SOUND));
                self.mut_block().sub_state = 0;
            }
            (_, Input::Nothing) => {}
        }
    }

    /// Screen 14 (*View Car* + *Car Setup*, `UpdateViewCar` `0x1004d0a0`, reader `FUN_1001b470`):
    /// the car of the viewed team (`DAT_1022e9b5`), without a list. Enter on page 1 starts the
    /// *Test Car* race.
    fn view_car_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match (self.page(), e) {
            (0, Input::Confirm) => {
                p.push(Request::Sound(ESCAPE_SOUND));
                self.car_setup_line = 0;
                self.mut_block().sub_state = 1;
            }
            (0, Input::Return) if self.screen == CAR_SETUP_17 => {
                // `FUN_10054320`, Esc: screen 9 with 17 as the previous one (`DAT_101e29a0 =
                // 0x11`).
                p.extend(self.go_to(EMAIL_LIST));
                self.previous = CAR_SETUP_17;
            }
            (0, Input::Return) => p.extend(self.go_to(EMAIL)),
            (0, _) => {}
            (_, Input::Confirm) => {
                self.game.player_car = self.shown_car();
                let track = if self.screen == CAR_SETUP_17 { 7 } else { 4 };
                let origin = RaceOrigin::CarSetup {
                    track,
                    region: self.campaign.region,
                    endurance_eb30: self.campaign.careers[1].mode_eb30,
                };
                self.open_door(origin, p);
            }
            (_, Input::Return) => {
                p.push(Request::Sound(ESCAPE_SOUND));
                self.mut_block().sub_state = 0;
            }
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
            (_, Input::Nothing) => {}
        }
    }

    /// How many lines screen 27 has (`FUN_1004c390`): 8 with session type 5, the Endurance career
    /// (`DAT_1021f200 == 1`) or coming from 18; 4 in the Sprint career.
    pub fn car_setup_27_lines(&self) -> usize {
        if self.game.session_kind == 5 || self.campaign.region == 1 || self.previous == SELECT_TRACK
        {
            8
        } else if self.campaign.region == 0 {
            4
        } else {
            8
        }
    }

    /// Screen 27 (*Car Setup*, `FUN_1004bf50`), reader `FUN_1001b470`: ↑/↓ stop at the ends; ←/→
    /// change the line (tyres, downforce and steering stop at the ends; the rest switches). The fuel
    /// moves 0.01 per frame with ←/→ held, also on the exit frame. *Enter* and *Escape* go back to
    /// the previous screen (40 if that was 27) and the return screen becomes 27 (type 5) or **13**
    /// (`0x1004c1c5..0x1004c1e3`). The reader plays `0xb` only on *Enter*, but the screen change
    /// (`FUN_10028050`) plays it again on both, so a single `0xb` is heard ([`Self::go_to`]).
    fn car_setup_27_screen(&mut self, e: Input, loaded: (bool, bool), p: &mut Vec<Request>) {
        let n = self.car_setup_27_lines();
        let eight = n == 8;
        let l = self.car_setup_line.min(n - 1);
        match e {
            Input::Top if l > 0 => {
                self.car_setup_line = l - 1;
                p.push(Request::Sound(MOVE_SOUND));
            }
            Input::Low if l + 1 < n => {
                self.car_setup_line = l + 1;
                p.push(Request::Sound(MOVE_SOUND));
            }
            Input::Left | Input::Right => {
                let d = e == Input::Right;
                let a = &mut self.game.adjustments;
                // In the 4-line form: 0 gearbox, 1 speedometer, 2 traction, 3 brakes.
                let case = if eight { l } else { [4, 7, 5, 6][l] };
                match case {
                    0 => a.tires = braked_step(&Tires::ALL, a.tires, d),
                    1 => {}
                    2 => a.downforce = braked_step(&Downforce::ALL, a.downforce, d),
                    3 => a.direction = braked_step(&Direction::ALL, a.direction, d),
                    4 => {
                        a.box_ = match a.box_ {
                            Transmission::Automatic => Transmission::Manual,
                            Transmission::Manual => Transmission::Automatic,
                        }
                    }
                    5 => a.traction_control = !a.traction_control,
                    6 => a.brake_assist = !a.brake_assist,
                    _ => {
                        a.speedometer = match a.speedometer {
                            Speedometer::Kmh => Speedometer::Mph,
                            Speedometer::Mph => Speedometer::Kmh,
                        }
                    }
                }
            }
            Input::Confirm | Input::Return => {
                let destination = if self.previous == CAR_SETUP_ADJUSTMENT {
                    NEXT_RACE
                } else {
                    self.previous
                };
                p.extend(self.go_to(destination));
                self.previous = if self.game.session_kind == 5 {
                    CAR_SETUP_ADJUSTMENT
                } else {
                    CHAMPIONSHIP_SEASON
                };
            }
            _ => {}
        }
        if eight && self.car_setup_line == 1 {
            let a = &mut self.game.adjustments;
            if loaded.0 {
                a.fuel -= 0.01;
            }
            if loaded.1 {
                a.fuel += 0.01;
            }
            a.fuel = a.fuel.clamp(0.1, 1.0);
        }
    }

    /// ←/→ on the *Car Setup* page: switches the option of the line (`FUN_1003b450`, `case 0..3`).
    fn invert_car_adjustment(&mut self) {
        let a = &mut self.game.adjustments;
        match self.car_setup_line {
            0 => {
                a.box_ = match a.box_ {
                    Transmission::Automatic => Transmission::Manual,
                    Transmission::Manual => Transmission::Automatic,
                }
            }
            1 => a.traction_control = !a.traction_control,
            2 => a.brake_assist = !a.brake_assist,
            _ => {
                a.speedometer = match a.speedometer {
                    Speedometer::Kmh => Speedometer::Mph,
                    Speedometer::Mph => Speedometer::Kmh,
                }
            }
        }
    }

    /// Screen 18 (Select Track): 5 lines; the track list, weather, time and pits change with ←/→.
    /// Enter on *Select* opens the race gate or, with pits, Car Setup 27.
    fn select_track_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        // During the track turn the update reads no keys (`0x1003cd4b`).
        if self.track_animation.direction != 0 {
            return;
        }
        let line = self.block().selected;
        match e {
            Input::Left | Input::Right => {
                let this_step = if e == Input::Left { -1 } else { 1 };
                // Every line stops at the ends.
                let walk = |v: u32, max: u32| (v as i32 + this_step).clamp(0, max as i32) as u32;
                match line {
                    0 => {
                        // Only starts the turn; the track changes halfway
                        // ([`Menus::advance_track`]).
                        let n = self.tracks.len();
                        let can = if this_step < 0 {
                            self.track_index > 0
                        } else {
                            self.track_index + 1 < n
                        };
                        if can {
                            self.track_animation.direction = this_step;
                            self.track_animation.name_sign = -1;
                            self.track_animation.pending_swap = true;
                        }
                    }
                    // Lines 1..3 are type 0: `FUN_1001aa00` plays `0xe` only when the value
                    // changes (`0x1001ae72`/`0x1001af54`).
                    1 => {
                        let new = walk(self.game.weather, 3);
                        if new != self.game.weather {
                            p.push(Request::Sound(VALUE_SOUND));
                        }
                        self.game.weather = new;
                    }
                    2 => {
                        let new = walk(self.hour_index, 3);
                        if new != self.hour_index {
                            p.push(Request::Sound(VALUE_SOUND));
                        }
                        self.hour_index = new;
                    }
                    3 => {
                        let before = self.current_pits() as u32;
                        let i = walk(before, 2);
                        if i != before {
                            p.push(Request::Sound(VALUE_SOUND));
                        }
                        self.set_pits(Pits::ALL[i as usize]);
                    }
                    _ => {}
                }
                if line == 1 || line == 2 {
                    self.recompute_hour(this_step);
                }
            }
            Input::Confirm => {
                // `FUN_1003cd40` requests sound 0 on every request (`0x1003cd6a`), but slot 0 never
                // has a sample (`lemans.pck` only fills slots 11..15, `FUN_100098c0`): it is
                // silent. Enter on line 0 plays the door's `0xb`.
                match line {
                    0 => self.open_door(RaceOrigin::SelectTrack, p),
                    3 => {
                        // With pits ≠ off, Enter opens Car Setup (27).
                        if self.current_pits().on() {
                            p.extend(self.go_to(CAR_SETUP_ADJUSTMENT));
                        }
                    }
                    4 => p.extend(self.go_to(SELECT_CAR)),
                    _ => {}
                }
            }
            _ => self.navigate_list(e, p),
        }
    }

    /// The chosen pits (`+0x20e5c`/`+0x20c74`).
    fn current_pits(&self) -> Pits {
        self.game.pits()
    }

    /// Writes the pits.
    fn set_pits(&mut self, p: Pits) {
        self.game.players = u32::from(p.on());
        self.game.mode_le_mans = u32::from(p == Pits::Professional);
    }

    /// Screen 42 (Championship): the first item is *New*/*Continue* depending on the season in
    /// progress.
    fn championship_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        // The list has 3, 4 or 5 items; the selection never falls outside it.
        self.hold_selection_42();
        self.navigate_list(e, p);
    }

    /// Clamps the selection of 42 to the last item when the list shrank.
    fn hold_selection_42(&mut self) {
        let n = self.items().len();
        let b = &mut self.blocks[CHAMPIONSHIP as usize];
        if n > 0 && b.selected >= n {
            b.selected = n - 1;
        }
    }

    /// Screen 40 (*Next Race*): on line 0, ←/→ switch *Qualify* between 1 and 3 laps, without wrap;
    /// sound `0xe` only when it changes.
    fn next_race_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Left | Input::Right if self.block().selected == 0 => {
                let three = e == Input::Right;
                if self.n3_lap_qualifying != three {
                    self.n3_lap_qualifying = three;
                    p.push(Request::Sound(VALUE_SOUND));
                }
            }
            Input::Confirm if self.block().selected == 0 => {
                let kind = if self.campaign.region == 0 { 9 } else { 10 };
                let three = self.n3_lap_qualifying;
                self.game.write_qualifying(kind, three);
                // `FUN_10021a70`: applies the round and the grid.
                let r = self.campaign.current_round();
                let ids: Vec<u32> = self
                    .campaign
                    .standings
                    .iter()
                    .map(|s| u32::from(s.team_id))
                    .collect();
                let player = u32::from(self.campaign.player_team);
                let region = self.campaign.region;
                self.game.prepare_qualifying(&r, &ids, player, region);
                self.factors_is_championship_mode();
                // `FUN_10021a70` ends with `+0x1c = 3`: the qualifying session opens.
                self.open_qualifying(p);
            }
            _ => self.navigate_list(e, p),
        }
    }

    /// Screen 16 (*Le Mans Track*, `FUN_100537f0`): ←/→ only on the two lists (item 0: 1/3 laps;
    /// item 2: the duration, no wrap); the rest is the generic navigation.
    fn screen_le_mans_track(&mut self, e: Input, p: &mut Vec<Request>) {
        let s = self.block().selected;
        match e {
            Input::Left | Input::Right if s == 0 => {
                let three = e == Input::Right;
                if self.the_3_lap_qualifying_le_mans != three {
                    self.the_3_lap_qualifying_le_mans = three;
                    p.push(Request::Sound(VALUE_SOUND));
                }
            }
            Input::Left if s == 2 && self.duration_le_mans > 0 => {
                self.duration_le_mans -= 1;
                p.push(Request::Sound(VALUE_SOUND));
            }
            Input::Right if s == 2 && self.duration_le_mans < DURATIONS_LE_MANS.len() - 1 => {
                self.duration_le_mans += 1;
                p.push(Request::Sound(VALUE_SOUND));
            }
            Input::Left | Input::Right => {}
            Input::Confirm if s == 0 => {
                let three = self.the_3_lap_qualifying_le_mans;
                self.game.write_qualifying(11, three);
                // `0x100537f0` case 0: `+0x20e44 = local_14[duration]` before type 11.
                let ticks = DURATIONS_LE_MANS[self.duration_le_mans];
                self.game.fields.e44 = ticks;
                // `FUN_10024430`: the same tail as the gate (track 7, 14:00, e54, factors…).
                self.game.write_24h_track(ticks);
                // Coming from 27 (`DAT_101e29a0 == 0x1b`): `+0x20e80 = 0` and `+0x20e7c = 0` (TC
                // and BA).
                if self.previous == CAR_SETUP_ADJUSTMENT {
                    self.game.adjustments.traction_control = false;
                    self.game.adjustments.brake_assist = false;
                }
                println!(
                    "le mans track: qualify type {} laps {} e44 {}",
                    self.game.session_kind, self.game.qualifying_laps, self.game.fields.e44
                );
                // `FUN_10024430`: the grid of 24; ends with `+0x1c = 3` (the session opens).
                self.mount_24h_grid(true);
                self.open_qualifying(p);
            }
            // `0x100537f0` case 3: `+0x209d8 = 5` before going to 27.
            Input::Confirm if s == 3 => {
                self.game.session_kind = 5;
                self.navigate_list(e, p);
            }
            _ => self.navigate_list(e, p),
        }
    }

    /// The return from a championship race (`FUN_100196a0`, branch `+0x209d8 == 3 || 4`): the
    /// result is computed (`FUN_10022e20`) and the screen becomes 30 (*Season Results*) at the end
    /// of the season or 15 (*Championship Standings*).
    pub fn after_championship_race(&mut self, arrival: &[u32]) -> Vec<Request> {
        if self.game.session_kind == 5 {
            // Branch `+0x209d8 == 5`: `FUN_100246f0`, then screen 31, which lists the first 24 of
            // `+0x20d44` ([`Menus::n24h_result`]).
            self.game.state = Door::Menus;
            self.n24h_result_per_class();
            self.n24h_result = arrival
                .iter()
                .take(LE_MANS_RESULT_LINES)
                .map(|&c| c as u8)
                .collect();
            return self.go_to(LE_MANS_RESULTS);
        }
        if !matches!(self.game.session_kind, 3 | 4) {
            return Vec::new();
        }
        let last = usize::from(self.campaign.round) + 1 == championship_data::ROUNDS_PER_SEASON;
        self.game.state = Door::Menus;
        let dismissed = self
            .campaign
            .championship_result(arrival, &mut self.game.attract_prng);
        self.go_to(if dismissed {
            EMAIL
        } else if last {
            SEASON_RESULTS
        } else {
            STANDINGS
        })
    }

    /// The 24 Hours result by class (`FUN_100246f0`). The player's class comes from the car `c =
    /// +0x20e04`: `c < 30` GT1, `c < 60` GT2, otherwise Prototype. Counts the cars of the class
    /// that arrived before the player and stores the best place.
    pub fn n24h_result_per_class(&mut self) {
        let player = self.game.player_car as i32;
        // 0 = ids 31..=59, 1 = ids > 60, 2 = ids < 30 (o `EBX` do original).
        let class = if player < 0x1e { 2 } else { (player > 0x3c) as usize };
        let in_class = |c: i32| match class {
            2 => c < 0x1e,
            1 => c > 0x3c,
            _ => c > 0x1e && c < 0x3c,
        };
        let n = (self.game.grid.car_number as usize).min(GRID_PLACES);
        let order = self.game.grid.start_order;
        let k = &mut self.campaign.careers[REGION_LE_MANS as usize];
        k.round = 0;
        let mut place = 0;
        for &c in &order[..n] {
            let c = c as i32;
            if !in_class(c) {
                continue;
            }
            if c != player {
                place += 1;
                continue;
            }
            // `[2]` = `DAT_1024de3c`, `[1]` = `de38`, `[0]` = `de34`.
            let best = &mut k.best_place_in_class[class];
            if place + 1 < *best || *best == 0 {
                *best = place + 1;
            }
            if place == 0 {
                k.round = [1, 2, 3][class];
            }
            break;
        }
        if order[0] as i32 == player {
            k.note_sum = 100;
            self.campaign.extra_offers[0] = true;
        }
    }

    /// Screen 15 (*Championship Standings*, update `FUN_100508b0`): it has no items; only Enter
    /// counts and goes back to 13. Escape does nothing.
    fn standings_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        if e == Input::Confirm {
            p.extend(self.go_to(CHAMPIONSHIP_SEASON));
        }
    }

    /// The only path that opens an e-mail: selects it, marks it as read (`FUN_10056130`: `+0x02 =
    /// 1`) and goes to screen 12.
    fn open_email(&mut self, i: usize, p: &mut Vec<Request>) {
        self.campaign.selected = i;
        if let Some(e) = self.campaign.emails.get_mut(i) {
            e.read = true;
        }
        p.extend(self.go_to(EMAIL));
    }

    /// **The key sound of the two mailboxes** (screens 9 and 12 of the rewrite): `FUN_1001b200`,
    /// which `UpdateMailScreen` (Championship) and `FUN_10056130` (24 Hours) call to read the keys,
    /// plays `0xc` on **every** key (↑ ↓ ← → *Enter* *Esc*), even when it does nothing, if sound is
    /// on (`+0x20a04`). The two updates play no other sound.
    fn mail_key_sound(e: Input, p: &mut Vec<Request>) {
        if matches!(
            e,
            Input::Top | Input::Low | Input::Left | Input::Right | Input::Confirm | Input::Return
        ) {
            p.push(Request::Sound(MOVE_SOUND));
        }
    }

    /// Screen 9 (the e-mail list): Enter opens the e-mail (screen 12).
    fn email_list_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        Self::mail_key_sound(e, p);
        let n = self.campaign.emails.len();
        match e {
            Input::Confirm => {
                if n == 0 {
                    return;
                }
                let i = self.block().selected.min(n - 1);
                // `UpdateMailScreen`, list: with round > 1, no team (fired) and the selected e-mail
                // of class != 3, Enter does not open it (it only resets the reveal `DAT_101e029c`,
                // which the list does not draw): only *Bye Bye!* can be read.
                if self.campaign.region != REGION_LE_MANS
                    && self.campaign.round > 1
                    && self.campaign.player_team == 0
                    && self.campaign.emails.get(i).is_some_and(|m| m.class != 3)
                {
                    return;
                }
                self.open_email(i, p);
            }
            // `UpdateMailScreen`, Escape in the list: with a team → 13; without a team and with
            // round > 0 → 34; otherwise → 42. Coming from 33 (`DAT_101e29a0 == 0x21`): with a team
            // -> 13, without one -> 28 in the Endurance and 42 in the Sprint. The 24 Hours have
            // their own path.
            Input::Return if self.campaign.region != REGION_LE_MANS => {
                let c = &self.campaign;
                let d = if self.email_from_telemetry {
                    if c.player_team != 0 {
                        CHAMPIONSHIP_SEASON
                    } else if c.region != 0 {
                        SELECT_MODE
                    } else {
                        CHAMPIONSHIP
                    }
                } else if c.player_team != 0 {
                    CHAMPIONSHIP_SEASON
                } else if c.round > 0 {
                    0x22
                } else {
                    CHAMPIONSHIP
                };
                p.extend(self.go_to(d));
            }
            Input::Return => self.lap(p),
            _ => {
                self.navigate_list(e, p);
                // The list cursor is the selected e-mail (`DAT_1024dcbd`) and moves the scroll.
                self.campaign.selected = self.block().selected.min(n.saturating_sub(1));
                self.campaign.hit_scroll();
            }
        }
    }

    /// Screen 12 (the open e-mail): the options depend on the class. The buttons are side by side
    /// (`FUN_1001b200`), so ←/→ move between them.
    fn email_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        Self::mail_key_sound(e, p);
        let e = match e {
            Input::Left => Input::Top,
            Input::Right => Input::Low,
            Input::Top | Input::Low => return,
            Input::Return => {
                p.extend(self.go_to(EMAIL_LIST));
                return;
            }
            e => e,
        };
        // `UpdateMailScreen` (button 0 = *Continue*): class 1/2/8 → 13, class 3 → 34.
        if e == Input::Confirm
            && self.block().selected == 0
            && self.campaign.region != REGION_LE_MANS
        {
            if let Some(class) = self.campaign.current_email().map(|m| m.class) {
                // Class 8 with a promised team (`+0x06` of the trailer) and the season not finished
                // (round ≠ 10): opens "Skip to Next Season?" (`FUN_1004e9f0`).
                if class == 8
                    && self.campaign.career().promised_team.is_some()
                    && usize::from(self.campaign.round) != championship_data::ROUNDS_PER_SEASON
                {
                    self.box_ = Some(Box::skip_season());
                    return;
                }
                let d = match class {
                    1 | 2 | 8 => Some(CHAMPIONSHIP_SEASON),
                    3 => Some(0x22),
                    _ => None,
                };
                if let Some(d) = d {
                    p.extend(self.go_to(d));
                    return;
                }
            }
        }
        if e == Input::Confirm {
            // Stores the viewed team (`+0xF7D5`).
            if let Some(item) = self.selected_item() {
                if item.action == Action::Screen(VIEW_CAR) {
                    if let Some(email) = self.campaign.current_email() {
                        self.campaign.view_team = email.team;
                    }
                }
                // `FUN_100560c0`: `DAT_1024dcc5` = the team of the 24 Hours e-mail.
                if item.action == Action::Screen(CAR_SETUP_17) {
                    if let Some(email) = self.campaign.current_email() {
                        self.view_team_24h = email.team;
                    }
                }
            }
        }
        self.navigate_list(e, p);
    }

    /// Screen 1 (Video Options; update `FUN_10030790`): line 0 changes the adapter and line 1 the
    /// resolution, both without wrap and with sound `0xe` only when they change.
    fn video_options_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Left | Input::Right => {
                let this_step = if e == Input::Left { -1 } else { 1 };
                let changed = match self.block().selected {
                    0 => self.options.cycle_adapter(this_step),
                    1 => self.options.cycle_resolution(this_step),
                    2 => self.options.cycle_display_mode(this_step),
                    _ => false,
                };
                if changed {
                    p.push(Request::Sound(VALUE_SOUND));
                }
            }
            _ => self.navigate_list(e, p),
        }
    }

    /// Screen 8 (Video Detail Options; update `FUN_1002fad0`): ←/→ change the option of the line
    /// (no wrap; sound `0xe` only if it changed) and Enter on *Back* returns.
    fn video_detail_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        self.apply_detail();
        match e {
            Input::Left | Input::Right => {
                let this_step = if e == Input::Left { -1 } else { 1 };
                // Only the lines that are lists: 0..7 always, 8 only with *install*, and the improvements.
                if let Some(i) = self.detail_of_line(self.block().selected) {
                    if self.options.detail.cycle(i, this_step) {
                        p.push(Request::Sound(VALUE_SOUND));
                    }
                }
            }
            _ => self.navigate_list(e, p),
        }
        self.apply_detail();
    }

    /// The values of the selected item when it is a type 0 list: `(how_many, current)`, which
    /// decides the ◄ ► arrows (`FUN_1000d8c0` → `FUN_1000c9a0`). `None` for other items.
    pub fn kind_0_item_values(&self) -> Option<(usize, usize)> {
        let s = self.block().selected;
        match self.screen {
            TIME_ATTACK_CHALLENGE => self.item_10_values(),
            // `FUN_10030960`: item 0 (the adapter) is type 0, `n = +0x20c48`, current `+0x20c4c`.
            VIDEO_OPTIONS if s == 0 => Some((self.options.adapters.len(), self.options.adapter)),
            // The *Display Mode* line (improvement) is a list of 3.
            VIDEO_OPTIONS if s == 2 => Some((DisplayMode::ALL.len(), self.options.display_mode.index())),
            // `FUN_1002f510`: item 0 (the controller, without the mouse) is type 0 with `n = min(8,
            // +0x20c6c − 1)`; item 3 is type 0 only with force feedback.
            CONTROLLER_OPTIONS => match self.selected_control_line()? {
                ControlLine::Controller => {
                    Some((self.options.controls.len().min(8), self.options.controller))
                }
                ControlLine::ActiveDevice => {
                    let (v, i) = self.options.device_choice();
                    Some((v.len(), i))
                }
                ControlLine::ForceFeedback if self.options.available_ffb => {
                    Some((2, usize::from(self.options.edited_map().ffb_on)))
                }
                _ => None,
            },
            // `FUN_1003dba0`: item 0 is type 4 (the carousel); Weather (4), Time (4) and Pits (3)
            // are type 0.
            SELECT_TRACK if s == 1 => Some((4, self.game.weather as usize)),
            SELECT_TRACK if s == 2 => Some((4, self.hour_index as usize)),
            SELECT_TRACK if s == 3 => Some((3, self.current_pits() as usize)),
            NEXT_RACE if s == 0 => Some((2, usize::from(self.n3_lap_qualifying))),
            LE_MANS_TRACK if s == 0 => {
                Some((2, usize::from(self.the_3_lap_qualifying_le_mans)))
            }
            LE_MANS_TRACK if s == 2 => Some((DURATIONS_LE_MANS.len(), self.duration_le_mans)),
            SOUND_OPTIONS => {
                let l = &self.sound_lists;
                match s {
                    0 if l.with_device => Some((
                        self.options.sound.devices.len().min(DEVICE_MAXIMUM),
                        l.device,
                    )),
                    1 if l.with_3d => Some((2, l.som3d)),
                    5 if l.with_device => Some((CHANNEL_CHOICES, l.channels)),
                    6 if l.with_device => Some((SPEAKERS.len(), l.speakers)),
                    _ => None,
                }
            }
            VIDEO_DETAIL => self.detail_of_line(s).map(|i| {
                (VIDEO_DETAIL_LABEL[i].choices.len(), usize::from(self.options.detail.value(i)))
            }),
            _ => None,
        }
    }

    /// The ◄ ► arrows rule of `FUN_1000c9a0` for a type 0 list with `n` values at `current`:
    /// `[left, right]`. With fewer than 2 values, only the text.
    pub fn kind_0_arrows(n: usize, current: usize) -> [bool; 2] {
        if n < 2 {
            [false, false]
        } else if current == 0 {
            [false, true]
        } else if current == n - 1 {
            [true, false]
        } else {
            [true, true]
        }
    }

    /// The [`VIDEO_DETAIL_LABEL`] option of line `s` of screen 8, if the line is a list: `0..7`
    /// always, 8 (*Force 2MB Textures*) only with *install*, and then the improvements
    /// ([`DETAIL_IMPROVEMENTS`]). `None` on *Back*.
    pub fn detail_of_line(&self, s: usize) -> Option<usize> {
        // The improvements start right after the original's lines (8 only with *install*).
        let base = if self.options.install { HD_SKY } else { FORCE_2MB };
        match s {
            _ if s < FORCE_2MB => Some(s),
            FORCE_2MB if self.options.install => Some(FORCE_2MB),
            _ if s >= base => DETAIL_IMPROVEMENTS.get(s - base).copied(),
            _ => None,
        }
    }

    /// The rule of `FUN_1002f920`: without *install*, *Force 2MB Textures* (`DAT_1024f028`) is
    /// always on.
    pub fn apply_detail(&mut self) {
        if !self.options.install {
            self.options.detail.force_2mb = true;
        }
    }

    /// The constructor of screen 2 (`FUN_1002d8d0`): selection on line 0 and the lists taken from
    /// the options.
    fn build_sound(&mut self) {
        self.blocks[SOUND_OPTIONS as usize].selected = 0;
        let s = &mut self.options.sound;
        let with_device = !s.devices.is_empty();
        let d = s.devices.get(s.device);
        // Without a device the original reads record 0 (zeros): no 3D.
        let with_3d = d.is_some_and(|d| d.has_3d);
        self.sound_lists = SoundLists {
            with_device,
            with_3d,
            device: if with_device { s.device } else { 0 },
            som3d: usize::from(!d.is_some_and(|d| d.som3d)),
            channels: match s.channels {
                8 => 0,
                16 => 1,
                32 => 2,
                64 => 3,
                CHANNELS_WITHOUT_LIMIT => 4,
                _ => 32,
            },
            speakers: match d.map_or(0, |d| d.speakers) {
                1 => 0,
                2 => 1,
                3 => 2,
                5 => 4,
                _ => 3,
            },
            music_origin: s.music_origin.index(),
        };
        if !with_device {
            s.commentary_volume = 0.0;
        }
    }

    /// Screen 2 (*Sound Options*; update `FUN_1002d220`):
    ///
    /// - lines 0/1/5/6 (lists): ←/→ change the value on each press, without wrap;
    /// - lines 2/3/4 (bars): move while the arrow is held;
    /// - the rest is the generic navigation.
    fn sound_options_screen(&mut self, e: Input, safe: (bool, bool), p: &mut Vec<Request>) {
        let line = self.block().selected;
        let ls = self.sound_lists;
        let from_line = self.items().get(line).map(|i| i.label);
        match e {
            // *Pause Music* (improvement; the line before *Back*): Off ← → On, without wrap.
            Input::Left | Input::Right
                if from_line == Some(Label::Sound(SoundLine::MusicPause)) =>
            {
                let s = &mut self.options.sound;
                let new = e == Input::Right;
                if s.music_pause != new {
                    s.music_pause = new;
                    p.push(Request::Sound(VALUE_SOUND));
                }
            }
            // Line 8 (improvement), only with *Audio CD*: no wrap, like the original's lists.
            Input::Left | Input::Right if line == 8 && ls.music_origin == 0 => {
                let s = &mut self.options.sound;
                let choices = s.cd_reader_choices();
                let i = choices
                    .iter()
                    .position(|c| *c == s.cd_reader)
                    .unwrap_or(0);
                let new = if e == Input::Left {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(choices.len() - 1)
                };
                if new != i {
                    s.cd_reader = choices[new].clone();
                    p.push(Request::Sound(VALUE_SOUND));
                }
            }
            // Line 7 (improvement) is a list like the original's, with or without devices.
            Input::Left | Input::Right if matches!(line, 0 | 1 | 5 | 6 | 7) => {
                let n = match line {
                    0 if ls.with_device => {
                        self.options.sound.devices.len().min(DEVICE_MAXIMUM)
                    }
                    1 if ls.with_3d => 2,
                    5 if ls.with_device => CHANNEL_CHOICES,
                    6 if ls.with_device => SPEAKERS.len(),
                    7 => MusicOrigin::HOW_MANY,
                    _ => 0,
                };
                let l = &mut self.sound_lists;
                let v = match line {
                    0 => &mut l.device,
                    1 => &mut l.som3d,
                    5 => &mut l.channels,
                    7 => &mut l.music_origin,
                    _ => &mut l.speakers,
                };
                let before = *v;
                if n > 0 {
                    if e == Input::Left {
                        *v = v.saturating_sub(1);
                    } else if *v + 1 < n {
                        *v += 1;
                    }
                }
                if *v != before {
                    p.push(Request::Sound(VALUE_SOUND));
                }
            }
            Input::Left | Input::Right => {}
            _ => self.navigate_list(e, p),
        }
        if self.screen != SOUND_OPTIONS {
            return;
        }
        let (left, right) = safe;
        // The line after this frame's navigation (the update reads `0x101f190c` after
        // `FUN_1001aa00`).
        let line = self.block().selected;
        let s = &mut self.options.sound;
        if !s.devices.is_empty() {
            let volume = match line {
                2 => Some(&mut s.sound_volume),
                3 => Some(&mut s.music_volume),
                4 => Some(&mut s.commentary_volume),
                _ => None,
            };
            if let Some(v) = volume {
                if left {
                    *v -= STEP_VOLUME;
                    if *v <= 0.0 {
                        *v = 0.0;
                    }
                }
                if right {
                    *v += STEP_VOLUME;
                    if *v >= 1.0 {
                        *v = 1.0;
                    }
                }
            }
        }
        self.apply_sound();
    }

    /// What the drawing of screen 2 applies every frame (`FUN_1002d060`, only with devices): the
    /// chosen device, its 3D, the channels and the speakers.
    pub fn apply_sound(&mut self) {
        let ls = self.sound_lists;
        let s = &mut self.options.sound;
        // Line 7 (improvement) does not depend on the devices.
        s.music_origin = MusicOrigin::from_index(ls.music_origin);
        if s.devices.is_empty() {
            return;
        }
        if ls.device != s.device {
            s.device = ls.device;
        } else if let Some(d) = s.devices.get_mut(s.device) {
            if d.has_3d {
                // If line 1 was created as text, the `+4` read is text (≠ 0) → off.
                d.som3d = ls.with_3d && ls.som3d == 0;
            }
        }
        let c = (1u64 << (ls.channels + 3)) as u32;
        if c != s.channels {
            s.channels = c;
        } else if let Some(d) = s.devices.get_mut(s.device) {
            d.speakers = ls.speakers as u8 + 1;
        }
    }

    /// Screen 3 (Controller Options; update `FUN_1002f250`, navigation `FUN_1001aa00`).
    ///
    /// - line 0 (the controller) and line 3 (FF, only if the controller has it) are lists;
    /// - the others open their screens.
    fn controller_options_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Left | Input::Right => {
                let right = e == Input::Right;
                let changed = match self.selected_control_line() {
                    // *Keyboard*, *Gamepad*, *Wheel*: only the connected ones, without wrap.
                    Some(ControlLine::ActiveDevice) => {
                        let (v, i) = self.options.device_choice();
                        let new = if right { Some(i + 1) } else { i.checked_sub(1) };
                        let new = new.and_then(|n| v.get(n));
                        if let Some(&a) = new {
                            self.options.preferred_device = a;
                        }
                        new.is_some()
                    }
                    Some(ControlLine::Controller) => {
                        // `FUN_1002f510`: the list has `min(8, +0x20c6c − 1)` values.
                        let n = self.options.controls.len().min(8);
                        let before = self.options.controller;
                        self.options.controller = if right {
                            (before + 1).min(n.saturating_sub(1))
                        } else {
                            before.saturating_sub(1)
                        };
                        self.options.controller != before
                    }
                    Some(ControlLine::ForceFeedback) if self.options.available_ffb => {
                        let before = self.options.edited_map().ffb_on;
                        self.options.edited_map_mut().ffb_on = right;
                        before != right
                    }
                    _ => false,
                };
                if changed {
                    p.push(Request::Sound(VALUE_SOUND));
                }
            }
            Input::Return => self.choose_last(p),
            _ => self.navigate_list(e, p),
        }
    }

    /// Screen 37 (Calibration; update `FUN_1002e4d0`): ←/→ move the bars. Left always makes the bar
    /// shorter: for sensitivities it adds `+0x51` to the divisor, for dead zones it subtracts
    /// `0x50`.
    fn calibration_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Left | Input::Right => {
                let left = e == Input::Left;
                let c = self.options.edited_map_mut();
                let sens = |v: i32| {
                    let d = if left {
                        STEP_SENSITIVITY
                    } else {
                        -STEP_SENSITIVITY
                    };
                    let v = (v + d).clamp(MINIMUM_CALIBRATION, MAXIMUM_SENSITIVITY);
                    if (v - DIRECT_SENSITIVITY).abs() <= STEP_SENSITIVITY / 2 {
                        DIRECT_SENSITIVITY
                    } else {
                        v
                    }
                };
                let zone = |v: i32| {
                    let d = if left {
                        -DEAD_STEP_ZONE
                    } else {
                        DEAD_STEP_ZONE
                    };
                    (v + d).clamp(MINIMUM_CALIBRATION, DEAD_MAXIMUM_ZONE)
                };
                match self.blocks[CALIBRATION as usize].selected {
                    0 => c.sens_x = sens(c.sens_x),
                    1 => c.sens_y = sens(c.sens_y),
                    2 => c.dead_zone_x = zone(c.dead_zone_x),
                    3 => c.dead_zone_y = zone(c.dead_zone_y),
                    _ => {}
                }
            }
            Input::Return => self.choose_last(p),
            _ => self.navigate_list(e, p),
        }
    }

    /// Screen 21 (*Driver History*, progress; update `FUN_10041f90`). The arrows move
    /// [`Menus::progress_cursor`] in the 2×2 grid and start the animation; Enter and Escape go
    /// back.
    fn progress_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        if self.progress_animation.direction != 0 {
            if e == Input::Return {
                p.extend(self.go_to(DRIVER_HISTORY));
            }
            return;
        }
        let c = self.progress_cursor;
        let walk = match e {
            Input::Left if c == 1 || c == 3 => Some((c - 1, 2)),
            Input::Right if c == 0 || c == 2 => Some((c + 1, 1)),
            Input::Top if c == 2 || c == 3 => Some((c - 2, 4)),
            Input::Low if c == 0 || c == 1 => Some((c + 2, 3)),
            Input::Confirm => {
                p.extend(self.go_to(DRIVER_HISTORY));
                None
            }
            Input::Return => {
                p.push(Request::Sound(ESCAPE_SOUND));
                p.extend(self.go_to(DRIVER_HISTORY));
                None
            }
            _ => None,
        };
        if let Some((cursor, direction)) = walk {
            self.progress_cursor = cursor;
            self.progress_animation = ProgressAnimation {
                direction,
                angle: 0.0,
            };
        }
    }

    /// Screen 38 (*Lap Records*; update `FUN_100435e0`). Enter and Escape go back to 39; ←/→ change
    /// the mode and ↑/↓ the class, each starting the slide animation.
    fn lap_record_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        if matches!(e, Input::Confirm | Input::Return) {
            self.navigate_list(e, p);
            return;
        }
        if self.record_animation.direction != 0 {
            return;
        }
        let direction = match e {
            Input::Left if self.record_column < 0 => 4,
            Input::Right if 1 - RECORD_COLUMNS < self.record_column => 3,
            Input::Top if self.record_line < 0 => 2,
            Input::Low if -2 < self.record_line => 1,
            _ => return,
        };
        self.record_animation = RecordAnimation {
            direction,
            angle: 0.0,
        };
    }

    /// Advances the animation of screen 38 by `dt` seconds (`DrawLapRecords`,
    /// `0x10043dde..0x10043fc8`): the angle grows `2π / fps` per frame and at `π/2` the column/row
    /// changes.
    pub fn advance_records(&mut self, dt: f32) {
        let a = &mut self.record_animation;
        if self.screen != LAP_RECORDS || a.direction == 0 {
            return;
        }
        a.angle += RECORD_SPEED * dt;
        if a.angle >= std::f32::consts::FRAC_PI_2 {
            match a.direction {
                4 => self.record_column += 1,
                3 => self.record_column -= 1,
                2 => self.record_line += 1,
                _ => self.record_line -= 1,
            }
            *a = RecordAnimation::default();
        }
    }

    /// The offset `(DAT_101ece28, DAT_101ece30)` of the content of 38, in px: stopped `column×640`
    /// / `row×480`; moving `ftol((n ± sin(angle)) × K)`.
    pub fn record_displacement(&self) -> (i32, i32) {
        let a = self.record_animation;
        let s = f64::from(a.angle.sin());
        let c = f64::from(self.record_column);
        let l = f64::from(self.record_line);
        let ftol = |v: f64| v as i32;
        let (cx, ly) = (self.record_column * 640, self.record_line * 480);
        match a.direction {
            4 => (ftol((c + s) * RECORD_PAGE_WIDTH), ly),
            3 => (ftol((c - s) * RECORD_PAGE_WIDTH), ly),
            2 => (cx, ftol((l + s) * RECORD_PAGE_HEIGHT)),
            1 => (cx, ftol((l - s) * RECORD_PAGE_HEIGHT)),
            _ => (cx, ly),
        }
    }

    /// The records of the track shown on 38: `trackNN.rec` or, if it does not open, `track07.rec`
    /// (`0x10043860..`); `None` without any.
    pub fn track_records(&self) -> Option<&[lm24_data::rec::RecordBlock]> {
        self.track_records
            .get(&self.record_track)
            .or_else(|| self.track_records.get(&RECORD_RESOURCE_TRACK))
            .map(Vec::as_slice)
    }

    /// The 1 s of the code accepted on 45 (`FUN_10040750`): `_DAT_101e2d0c += 1/fps` per frame;
    /// past 1.0 it clears `DAT_101e2e10` ([`Menus::accepted_code`]) and applies the effect.
    pub fn advance_code(&mut self, dt: f32) -> Vec<Request> {
        self.campaign.language = self.options.language;
        let mut p = Vec::new();
        if self.screen != DRIVER_HISTORY {
            // The update of 45 no longer runs: the pending code is lost, but the flag
            // `DAT_101e2e10` and `_DAT_101e2d0c` stay.
            self.pending_code = None;
            // `FUN_10048220` (13, 9, 12, 0): global accumulator `_DAT_101e2e20`, sound 0xd every
            // frame, cleared only after 1 s (`0x10048250`/`0x1004825a`).
            if self.accepted_code && self.reads_code_flash() {
                self.flash_accumulator += dt;
                if self.flash_accumulator > 1.0 {
                    self.accepted_code = false;
                    self.flash_accumulator = 0.0;
                } else {
                    p.push(Request::Sound(CODE_FLASH_SOUND));
                }
            }
            return p;
        }
        let Some(code) = self.pending_code else {
            return p;
        };
        self.code_time += dt;
        if self.code_time <= 1.0 {
            // `FUN_10047ec0`, `0x10047f05`: sound 0xd plays before the lines, in every frame.
            p.push(Request::Sound(CODE_FLASH_SOUND));
            return p;
        }
        self.pending_code = None;
        self.accepted_code = false;
        self.code_time = 0.0;
        self.campaign.code_effect(NAME_CODES[code], &mut self.game.attract_prng);
        match NAME_CODES[code].to_ascii_lowercase().as_str() {
            "alltracksplease" => {
                self.open_tracks(&CUP_TRACKS);
                self.open_tracks(&[CODE_TRACK]);
            }
            "makeitpeasy" => self.easy = true,
            "makeitnormal" => self.easy = false,
            "prevoff" => self.prevoff = true,
            _ => {}
        }
        if let Some(v) = crate::car_codes::code_speedo(NAME_CODES[code]) {
            self.code_speedo = v;
        }
        if let Some(b) = crate::car_codes::TestBlock::from_code(NAME_CODES[code]) {
            self.test_block = Some(b);
            // The branch ends with `+0x1c = 3` (`0x100411eb`): the test race opens at once.
            self.open_door(RaceOrigin::CarCode { car: b.e20e04 }, &mut p);
        }
        match code {
            6 | 10 => p.extend(self.go_to(EMAIL_LIST)),
            // `endoffers`: `DAT_101f9930 = 0xc` with `DAT_101ef624 = 0` -> 12 opens on the list.
            7 => p.extend(self.go_to(EMAIL_LIST)),
            4 | 5 => p.extend(self.go_to(ARCADE)),
            _ => {}
        }
        println!("code {code} applied, screen {}", self.screen);
        p
    }

    /// Whether the code flash is running (`DAT_101e2e10 != 0` on 45). The original then calls
    /// `FUN_10047ec0` every frame: 19 white lines.
    pub fn code_flash(&self) -> bool {
        self.accepted_code
            && (self.reads_code_flash()
                || (self.screen == DRIVER_HISTORY && self.pending_code.is_some()))
    }

    /// The drawing of the current screen calls `FUN_10048220` with `DAT_101e2e10` on: screens 0,
    /// 9, 12 and 13 always ([`global_flash_screen`]); screen **10** (`FUN_100351d0`, `0x10035362`)
    /// only inside the *New Cup Available* notice branch (`DAT_101e2988 != 0`).
    fn reads_code_flash(&self) -> bool {
        global_flash_screen(self.screen)
            || (self.screen == TIME_ATTACK_CHALLENGE && self.cup.news_notice)
    }

    /// Advances the animation of screen 21 by `dt` seconds (`0x100422f4`..`0x1004247c`): the angle
    /// grows `5.6548667 / fps` per frame and at π/2 the cursor changes corner.
    pub fn advance_progress(&mut self, dt: f32) {
        let a = &mut self.progress_animation;
        if self.screen != DRIVER_HISTORY_PROGRESS || a.direction == 0 {
            return;
        }
        a.angle += PROGRESS_SPEED * dt;
        if a.angle >= std::f32::consts::FRAC_PI_2 {
            *a = ProgressAnimation::default();
        }
    }

    /// One frame of the animations of screen 18 ([`TrackAnimation`]); does nothing on other
    /// screens. The track changes halfway through the turn (≈ 0.25 s after the arrow).
    pub fn advance_track(&mut self, dt: f32) {
        if self.screen == crate::select_track_demo::SELECT_TRACK_DEMO {
            return self.advance_demo_select_track(dt);
        }
        if self.screen != SELECT_TRACK {
            return;
        }
        // O `fps` do original: `1000 / (dt_ms + 1)` (`0x10092e9c`).
        let fps = 1000.0 / ((dt * 1000.0) as u32 as f32 + 1.0);
        let a = &mut self.track_animation;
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
        a.angle += 4.0 * std::f32::consts::PI / fps;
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
            self.track_swap(direction);
        }
    }

    /// Sets the "available" byte of tracks `numbers`.
    pub(crate) fn open_tracks(&mut self, numbers: &[u32]) {
        for &n in numbers {
            if !self.open_tracks.contains(&n) {
                self.open_tracks.push(n);
            }
        }
    }

    /// The tracks of the loaded game (`0x100444a8..0x1004452f`, after reading the `.sav`): with
    /// 6/7/8, 9/10/11, 0/1/2 or 3/4/5 done, [`CUP_TRACKS`] open.
    pub fn loaded_game_tracks(&mut self) {
        let f = &self.campaign.done_stages;
        if [[6, 7, 8], [9, 10, 11], [0, 1, 2], [3, 4, 5]].iter().any(|g| g.iter().all(|&t: &usize| f[t])) {
            self.open_tracks(&CUP_TRACKS);
        }
    }

    /// Changes the track (`FUN_1003cc30`): one step in the list, without wrap; recomputes the time
    /// (tracks 6 and 8 force it).
    fn track_swap(&mut self, direction: i32) {
        let n = self.tracks.len();
        if n == 0 {
            return;
        }
        let i = self.track_index as i32 + direction;
        if i >= 0 && (i as usize) < n {
            self.track_index = i as usize;
            self.game.track_number = self.tracks[self.track_index];
        }
        self.recompute_hour(0);
    }

    /// The time that the drawing of 18 recomputes every frame (`FUN_1003d1c0`): track 6 → index 0
    /// and `+0x20e50 = 0`; track 8 → index 2 and 12:00; otherwise from the index.
    fn recompute_hour(&mut self, this_step: i32) {
        let i = &mut self.hour_index;
        let j = &mut self.game;
        match j.track_number {
            6 => {
                *i = 0;
                j.day_hour = 0;
            }
            8 => {
                *i = 2;
                j.day_hour = 0xa8c0;
            }
            _ => j.day_hour = *i * 0x5460,
        }
        if (j.weather == 2 || j.weather == 3) && (*i == 1 || *i == 3) && this_step != 0 {
            *i = (*i as i32 + this_step).rem_euclid(4) as u32;
            j.day_hour = *i * 0x5460;
        }
        // `0x1003d0b4`: the update writes the index to `+0x20e58`.
        j.fields.e58 = *i;
    }

    /// The stages with a marker at the current corner of screen 21 (`FUN_10041b40`), only with the
    /// animation stopped. Cursors 2 and 3 use other data: see
    /// [`Menus::championship_marks_in_progress`].
    pub fn marked_stages_in_progress(&self) -> Vec<usize> {
        if self.progress_animation.direction != 0 {
            return Vec::new();
        }
        let in_corner = |k: usize| match self.progress_cursor {
            0 => k <= 5 || (12..=14).contains(&k),
            1 => (6..=11).contains(&k) || k >= 15,
            _ => false,
        };
        (0..STAGES)
            .filter(|&k| self.campaign.done_stages[k] && in_corner(k))
            .collect()
    }

    /// The marks of pages 2 and 3 of screen 21 (`FUN_10041b40`, after the stage loop), only with
    /// the animation stopped; returns the slot in the page's position table.
    /// - cursor 2: for careers 0 and 1 (`piVar4 = &DAT_1022eb28`, step `0xf988`), a
    ///   [`Career::best_place_in_class`] of 1: `[0]` → slot `3r + 2`, `[1]` → `3r + 1`,
    ///   `[2]` → `3r` (table `0x10095d60`, 6 positions);
    /// - cursor 3: career 2 (`DAT_1024de34/38/3c == 1`) → slots 0, 1, 2, and its
    ///   [`Career::note_sum`] (`DAT_1024de30 == 100`) → slot 3.
    pub fn championship_marks_in_progress(&self) -> Vec<usize> {
        if self.progress_animation.direction != 0 {
            return Vec::new();
        }
        let mut v = Vec::new();
        match self.progress_cursor {
            2 => {
                for r in 0..2 {
                    let m = self.campaign.careers[r].best_place_in_class;
                    for (i, slot) in [(0, 3 * r + 2), (1, 3 * r + 1), (2, 3 * r)] {
                        if m[i] == 1 {
                            v.push(slot);
                        }
                    }
                }
            }
            3 => {
                let k = &self.campaign.careers[usize::from(REGION_LE_MANS)];
                for i in 0..3 {
                    if k.best_place_in_class[i] == 1 {
                        v.push(i);
                    }
                }
                if k.note_sum == 100 {
                    v.push(3);
                }
            }
            _ => {}
        }
        v
    }

    /// The drawing origin of the 1280×960 image of screen 21, in 640×480 pixels. Stopped: the
    /// corner of the cursor (table `0x10095cb0`); moving: between the two corners by `sin(angle)`.
    pub fn progress_origin(&self) -> (i32, i32) {
        let (x, y) = PROGRESS_CORNERS[self.progress_cursor.min(3) as usize];
        let a = self.progress_animation;
        let s = a.angle.sin();
        match a.direction {
            1 => (x + 640 + (s * -640.0) as i32, y),
            2 => (x - 640 + (s * 640.0) as i32, y),
            3 => (x, y + 480 + (s * -480.0) as i32),
            4 => (x, y - 480 + (s * 480.0) as i32),
            _ => (x, y),
        }
    }

    /// Screen 36 (*Player Name* + language, the first run; update `FUN_100468b0`, drawing
    /// `FUN_10046a80`).
    ///
    /// Phase 1 (choose the language): ←/→ change the pending language without wrap; Enter confirms
    /// it and goes to phase 2. Phase 2: typing the name ([`Menus::write_in_name`]).
    fn name_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        if self.writing_name {
            return;
        }
        let i = self.pending_language;
        let new = match e {
            Input::Left if i > 0 => i - 1,
            Input::Right if (i as usize) < LANGUAGES.len() - 1 => i + 1,
            Input::Confirm => {
                self.options.language = i;
                if self.previous == OPTIONS {
                    // `FUN_10025d50` builds the menus again with screen 36 active: item 0 of 24
                    // becomes *Race*.
                    self.build_24_text(false);
                    p.extend(self.go_to(OPTIONS));
                } else {
                    self.writing_name = true;
                }
                return;
            }
            Input::Return if self.previous == OPTIONS => {
                p.push(Request::Sound(ESCAPE_SOUND));
                p.extend(self.go_to(OPTIONS));
                return;
            }
            _ => return,
        };
        self.pending_language = new;
        p.push(Request::Video(format!("flag{new}.avi")));
        p.push(Request::Sound(VALUE_SOUND));
    }

    /// A character typed on screen 36, phase 2 (`FUN_100267b0`). The host translates the keys:
    /// `'#'` = Backspace, `'^'` = Enter, `'!'` = Escape, `'~'` = none. Up to 15 characters; Enter
    /// needs at least 2, as in the original.
    pub fn written_char(&mut self, c: char) -> Vec<Request> {
        let mut p = Vec::new();
        if self.screen == REPLAYS {
            self.replay_char(c);
            return p;
        }
        if self.screen == SAVE_GAME_LIST {
            self.save_char(c, &mut p);
            return p;
        }
        if self.screen == SAVE_GAME_NAME {
            self.new_game_char(c, &mut p);
            return p;
        }
        if self.screen == DRIVER_HISTORY {
            self.driver_name_char(c, &mut p);
            return p;
        }
        if self.screen != PLAYER_NAME || !self.writing_name {
            return p;
        }
        let n = self.player_name.chars().count();
        match c {
            '#' => {
                self.player_name.pop();
            }
            '^' if n > 1 => {
                self.writing_name = false;
                self.campaign.language = self.options.language;
                self.campaign
                    .profile_start(&mut self.game.attract_prng);
                p.extend(self.go_to(MAIN_MENU));
            }
            '^' | '!' | '~' => {}
            _ if n < 15 => self.player_name.push(c),
            _ => {}
        }
        p
    }

    /// Screen 5 (*Define Keys*; update `FUN_100338b0`).
    ///
    /// - While waiting ([`Menus::waiting_key`]) the update does not run; the key comes through
    ///   [`Menus::capture_key`].
    /// - Enter on an action starts waiting; *Reset to Default* restores the keys; *Back* needs
    ///   every action defined (message 6).
    fn screen_of_sets_keys(&mut self, e: Input, p: &mut Vec<Request>) {
        if self.waiting_key.is_some() {
            if e != Input::Return {
                return;
            }
            self.waiting_key = None;
        }
        match (e, self.block().selected) {
            (Input::Confirm, i) if i < ACTION_NAMES.len() => self.waiting_key = Some(i),
            (Input::Confirm, RESET_LINE_KEYS) => self.restore_keys(),
            _ => self.navigate_list(e, p),
        }
    }

    /// The key captured on screen 5 (`FUN_10031c80`): first clears (`Binding::Nothing`, `0xFF`) any
    /// other action that had it, then stores it.
    pub fn captured_key(&mut self, l: Binding) -> bool {
        let Some(i) = self.waiting_key.take() else {
            return false;
        };
        let bindings = &mut self.options.key_map_mut().bindings;
        for (j, other) in bindings.iter_mut().enumerate() {
            if j != i && same_binding(*other, l) {
                *other = Binding::Nothing;
            }
        }
        bindings[i] = l;
        true
    }

    /// *Reset to Default* of screen 5 (`FUN_10030c20`): restores only the 15 bindings to the
    /// default keys (`KEYBOARD_DEFAULTS`).
    pub fn restore_keys(&mut self) {
        let standard = if self.options.edit_controller() {
            Mapping::controller()
        } else if self.options.edit_steering_wheel() {
            Mapping::modern_steering_wheel()
        } else {
            Mapping::keyboard()
        };
        self.options.key_map_mut().bindings = standard.bindings;
    }

    /// Escape of `FUN_1001aa00`: chooses the last item and confirms it (sound `0xb`).
    fn choose_last(&mut self, p: &mut Vec<Request>) {
        let items = self.items();
        let Some(last) = items.last().copied() else {
            return;
        };
        self.mut_block().selected = items.len() - 1;
        p.push(Request::Sound(ESCAPE_SOUND));
        self.execute(last.action, p);
    }

    /// Screen 20 (`FUN_10044c60`). When saving (`DAT_101eca60 == 1`):
    ///
    /// - Enter on *Empty* opens the name (*Enter Game Name:*, `DAT_101e2d64 = 1`), which starts
    ///   empty;
    /// - Enter on a game asks *Overwrite - Are You Sure?*.
    fn save_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        if self.save_name.is_some() {
            return;
        }
        let i = self.block().selected;
        let n = self.saved_games.len().min(SAVE_MAXIMUM);
        if e == Input::Confirm && self.save_mode == Some(SaveMode::Save) {
            if i < n {
                self.box_ = Some(Box {
                    action: BoxAction::Overwrite,
                    affirmative: false,
                    second: false,
                });
                return;
            }
            if i == n && n < SAVE_MAXIMUM {
                self.save_name = Some(self.player_name.chars().take(15).collect());
                return;
            }
        }
        // Load (`UpdateSaveGameMenu`, `DAT_101eca60 == 0`): Enter on a game of the list asks for
        // `LoadCareerSave`.
        if e == Input::Confirm && self.save_mode == Some(SaveMode::Load) && i < n {
            p.push(Request::LoadNamed(self.saved_games[i].clone()));
            return;
        }
        // Delete (`DrawSaveGameMenu`, `DAT_101eca60 == 3`): Enter on a game opens the box.
        if e == Input::Confirm && self.save_mode == Some(SaveMode::Erase) && i < n {
            self.box_ = Some(Box {
                action: BoxAction::Erase,
                affirmative: false,
                second: false,
            });
            return;
        }
        self.navigate_list(e, p);
        // Changing the selection reads the header again (`ReadSaveHeader`).
        if self.block().selected != i {
            p.extend(self.request_header());
        }
    }

    /// A character in the save name (`FUN_100267b0`): `'#'` deletes, `'^'` confirms with 2 or more
    /// characters; if the name already exists, message 10.
    fn save_char(&mut self, c: char, p: &mut Vec<Request>) {
        let Some(name) = self.save_name.as_mut() else {
            return;
        };
        let n = name.chars().count();
        match c {
            '#' => {
                name.pop();
            }
            '^' if n > 1 => {
                let name = name.clone();
                // `0x10044c60`: the name is compared (`__strcmpi`) with every entry of the list,
                // *Empty* (in the current language) included.
                if self
                    .saved_games
                    .iter()
                    .any(|j| j.eq_ignore_ascii_case(&name))
                    || name.eq_ignore_ascii_case(&self.empty_in_language)
                {
                    p.extend(self.show_message(10));
                } else {
                    // With `DAT_101e2e18 ≠ 0` and success the original skips closing the name
                    // (`goto LAB_100457f7`): it stays open until the game quits. A failure closes
                    // it.
                    if !self.exit_after_of_save {
                        self.save_name = None;
                    }
                    self.save_per_top = false;
                    p.push(Request::SaveAs(name));
                }
            }
            '^' | '!' | '~' => {}
            _ if n < 15 => name.push(c),
            _ => {}
        }
    }

    /// A character in the name of *New Game* (`FUN_10045fc0`, screen 46): `'#'` deletes, `'!'`
    /// (Esc) gives up, `'~'` is ignored and the others are added up to 15. `'^'` with 2 or more
    /// starts the new profile.
    fn new_game_char(&mut self, c: char, p: &mut Vec<Request>) {
        let Some(name) = self.save_name.as_mut() else {
            return;
        };
        let n = name.chars().count();
        match c {
            '#' => {
                name.pop();
            }
            '!' => {
                // `DAT_101e2d64 = 0`; `DAT_101e2d84` stays as it is.
                self.new_game_name = self.save_name.take().unwrap_or_default();
            }
            '^' if n > 1 => {
                self.player_name = self.save_name.take().unwrap_or_default();
                // `FUN_1001c7e0` reads `lmcds.dat` again (the calendar stays the same) and draws
                // the season.
                self.campaign = Championship {
                    seasons: self.campaign.seasons,
                    extra_offers: self.campaign.extra_offers,
                    saved_tuning: self.campaign.saved_tuning,
                    language: self.options.language,
                    ..Championship::default()
                };
                self.campaign.profile_start(&mut self.game.attract_prng);
                // `0x1004617a`: after `FUN_1001c7e0`, the player's save name (`*DAT_1024eeb4`)
                // becomes `"default"`.
                self.current_save_name = "default".to_string();
                let closed = std::mem::take(&mut self.open_tracks);
                self.tracks.retain(|n| !closed.contains(n));
                p.extend(self.go_to(MAIN_MENU));
            }
            '^' | '~' => {}
            _ if n < 15 => name.push(c),
            _ => {}
        }
    }

    /// A character in *Change Driver Name* (`FUN_10040750`, screen 45): `'#'` deletes, `'!'` gives
    /// up, `'~'` is ignored, the others are added up to 15. `'^'` with 2 or more compares the 15
    /// codes and then changes the name.
    fn driver_name_char(&mut self, c: char, _p: &mut Vec<Request>) {
        let Some(name) = self.save_name.as_mut() else {
            return;
        };
        let n = name.chars().count();
        match c {
            '#' => {
                name.pop();
            }
            '!' => self.save_name = None,
            '^' if n > 1 => {
                let name = self.save_name.take().unwrap_or_default();
                let code = NAME_CODES
                    .iter()
                    .position(|k| k.eq_ignore_ascii_case(&name));
                self.accepted_code = code.is_some();
                // `DAT_101e2e10 = 1`; the name does not change. The effect is applied 1 s later
                // ([`Menus::advance_code`]).
                self.pending_code = code;
                self.code_time = 0.0;
                if code.is_none() {
                    self.player_name = name.clone();
                }
                println!(
                    "name {:?} code {} screen {}",
                    name,
                    if code.is_some() { "yes" } else { "no" },
                    self.screen
                );
                // `DAT_101ef624 = 0` (the block of 45, not that of the destination).
                self.blocks[DRIVER_HISTORY as usize].sub_state = 0;
            }
            '^' | '~' => {}
            _ if n < 15 => name.push(c),
            _ => {}
        }
    }

    /// The host's answer to [`Request::SaveAs`]: message 1 (*Game Saved OK*) or 4 (*Save Game
    /// Failed*) and, in both cases, back to the previous screen.
    pub fn saved(&mut self, name: &str, ok: bool) -> Vec<Request> {
        let mut p = Vec::new();
        // A failure closes the name (`DAT_101e2d64 = 0`, `DAT_101e29d4 = 0`).
        if !ok {
            self.save_name = None;
        }
        if ok {
            self.already_saved = true;
            // `strcpy(DAT_1024eeb4, name)`: when overwriting a game, only if the current one was
            // not `default`.
            if !(self.save_per_top && self.current_save_name.eq_ignore_ascii_case("default")) {
                self.current_save_name = name.to_string();
            }
            if !self
                .saved_games
                .iter()
                .any(|j| j.eq_ignore_ascii_case(name))
            {
                self.saved_games.push(name.to_string());
                self.saved_games.sort_by_key(|n| n.to_ascii_lowercase());
            }
        }
        p.extend(self.show_message(if ok { 1 } else { 4 }));
        // `DrawSaveGameMenu`: saved with `DAT_101e2e18` stays on 20 (the message closes and the
        // game quits); a failure clears the flag and goes back as usual.
        if ok && self.exit_after_of_save {
            return p;
        }
        self.exit_after_of_save = false;
        let previous = self.previous;
        p.extend(self.go_to(previous));
        p
    }

    /// The host's answer to [`Request::LoadNamed`] (`UpdateSaveGameMenu`, `0x10044970`): with the
    /// game read, message 0 (*Game Loaded OK*) and the career becomes the loaded one; otherwise
    /// message 3.
    pub fn loaded(&mut self, name: &str, championship: Option<Championship>) -> Vec<Request> {
        let mut p = Vec::new();
        let ok = championship.is_some();
        if let Some(c) = championship {
            self.apply_loaded_game(name, c);
        }
        p.extend(self.show_message(if ok { 0 } else { 3 }));
        let previous = self.previous;
        p.extend(self.go_to(previous));
        p
    }

    /// What `LoadCareerSave` does to the state with a `.sav` read, without a message or a screen
    /// change: [`Self::loaded`] of screen 20 and the automatic load at startup (improvement).
    pub fn apply_loaded_game(&mut self, name: &str, mut c: Championship) {
        c.join_calendar(&self.campaign.seasons);
        // `LoadCareerSave` calls `UnpackCareerSave` right after reading the file.
        c.rebuild_emails_from_sav(&mut self.game.attract_prng);
        self.campaign = c;
        self.loaded_game_tracks();
        // `DAT_1024de40` is `+0x184` of the trailer of region 2.
        self.game.mode_le_mans_1024de40 = self.campaign.careers[usize::from(REGION_LE_MANS)].mode_eb30;
        self.current_save_name = name.chars().take(15).collect();
    }

    /// The host's answer to [`Request::EraseNamed`] (`DrawSaveGameMenu`): deleted, message 2 and
    /// the name leaves the list; otherwise message 5.
    pub fn cleared(&mut self, name: &str, ok: bool) -> Vec<Request> {
        let mut p = Vec::new();
        if ok {
            self.saved_games
                .retain(|j| !j.eq_ignore_ascii_case(name));
        }
        p.extend(self.show_message(if ok { 2 } else { 5 }));
        let previous = self.previous;
        p.extend(self.go_to(previous));
        p
    }

    /// Shows a pop-up message (`DAT_1024e700`).
    pub fn show_message(&mut self, n: usize) -> Vec<Request> {
        self.message = Some(n.min(MESSAGES.len() - 1));
        self.message_ms = 0;
        vec![Request::Message(n.min(MESSAGES.len() - 1))]
    }

    /// The time of the pop-up message: after 3 s it closes by itself (`FUN_10025670`).
    pub fn message_step(&mut self, dt_ms: u32) -> Vec<Request> {
        if self.message.is_none() {
            return Vec::new();
        }
        self.message_ms = self.message_ms.saturating_add(dt_ms);
        if self.message_ms >= 3000 {
            self.message = None;
            self.message_ms = 0;
            // With `DAT_101e2e18` the message closes and the game quits (`+0x1c = -1`).
            if std::mem::take(&mut self.exit_after_of_save) {
                self.game.state = Door::Exit;
                return vec![Request::Exit];
            }
        }
        Vec::new()
    }

    /// The state as text.
    pub fn report(&self) -> String {
        let item = self
            .selected_item()
            .map(|i| self.item_text(&i))
            .unwrap_or_default();
        let (h, m) = self.game.hour_and_minutes();
        format!(
            "screen {} ({})  item {}/{} {}\ngate {:?}  session type {}\ntrack {}  car {}  weather {}  time {}\nlanguage {}  resolution {}  UI scale {:.3}\nrace: gearbox {:?}  saved {}  career: region {} stage {} round {} team {}",
            self.screen,
            self.description().name,
            self.block().selected,
            self.items().len(),
            item,
            self.game.state,
            self.game.session_kind,
            self.game.track_number,
            self.game.player_car,
            self.game.weather,
            format!("{h:02}:{m:02}"),
            LANGUAGES[(self.options.language as usize).min(5)],
            self.options.video.resolution,
            self.options.video.ui_scale(),
            self.box_.map(|c| c.action),
            self.already_saved,
            self.campaign.region,
            self.campaign.stage,
            self.campaign.round,
            self.campaign.player_team,
        )
    }
}

//
// 9b. The footer of each screen
//

/// The left text of the footer by language (EN, FR, DE, ES, IT, PT), table `0x1008584c`.
pub const FOOTER_MOVE: [&str; 6] = [
    "Up/Down - Move Menu",
    "Haut/Bas - Parcourir le menu",
    "Auf/Ab - Blättern",
    "Arriba/Abajo - Desplaza",
    "Su/Giù - Movimento nei Menu",
    "Acima/Abaixo - Mover Menu",
];
/// *Enter - Select*, table `0x10085834`.
pub const FOOTER_CHOOSE: [&str; 6] = [
    "Enter - Select",
    "Entrée - Valider",
    "Eingabetaste - Auswählen",
    "Aceptar - Seleccionar",
    "Invio - Selezione",
    "Entrar - Seleccionar",
];
/// *Left/Right - Select*: `"%s/%s - %s"` (`0x10095588`) with *Left* (`0x10086e20`), *Right*
/// (`0x10086e38`) and *Select* (`0x10085d5c`).
pub const FOOTER_LR_CHOOSE: [&str; 6] = [
    "Left/Right - Select",
    "Gauche/Droite - Sélectionner",
    "Links/Rechts - Auswählen",
    "Izquierda/Derecha - Seleccionar",
    "Sinistra/Destra - Scegli",
    "Esquerda/Direita - Seleccionar",
];
/// *Left/Right - Increase/Decrease*: the same format with table `0x1008575c`.
pub const FOOTER_LR_INCREASE: [&str; 6] = [
    "Left/Right - Increase/Decrease",
    "Gauche/Droite - Augmenter/Diminuer",
    "Links/Rechts - Erhöhen/Verringern",
    "Izquierda/Derecha - Aumentar/Disminuir",
    "Sinistra/Destra - Aumenta/Riduci",
    "Esquerda/Direita - Aumentar/Diminuir",
];
/// *Enter - Change Key*: `"%s - %s"` (`0x10084f74`) with *Enter* (`0x10085744`) and *Change Key*
/// (`0x10087060`).
pub const FOOTER_CHANGE_KEY: [&str; 6] = [
    "Enter - Change Key",
    "Entrée - Changer la Touche",
    "Eingabetaste - Taste ändern",
    "Aceptar - Cambiar tecla",
    "Invio - Cambia Tasto",
    "Entrar - Mudar o Comando",
];
/// *Enter - Back*: `"%s - %s"` with *Enter* and table `0x10085f24`.
pub const FOOTER_RETURN: [&str; 6] = [
    "Enter - Back",
    "Entrée - Retour",
    "Eingabetaste - Zurück",
    "Aceptar - Atrás",
    "Invio - Indietro",
    "Entrar - Voltar",
];
/// *Esc - Back*: `"Esc - %s"` (`0x10095f60`) with table `0x10085f24`, the only footer text of
/// screen 20.
pub const FOOTER_ESC_RETURN: [&str; 6] = [
    "Esc - Back",
    "Esc - Retour",
    "Esc - Zurück",
    "Esc - Atrás",
    "Esc - Indietro",
    "Esc - Voltar",
];
/// *- Cycle*: `"- %s"` (`0x10095dc4`) with table `0x10085894`.
pub const FOOTER_CYCLE: [&str; 6] = [
    "- Cycle",
    "- Changer",
    "- Blättern",
    "- Alternar",
    "- Cambia",
    "- Ciclo",
];

/// *Left/Right - Modes* in the 6 languages (tables `0x10086e20`, `0x10086e38` and `0x1008602c`;
/// screen 38).
pub const MODE_FOOTER: [&str; 6] = [
    "Left/Right - Modes",
    "Gauche/Droite - Modes",
    "Links/Rechts - Modi",
    "Izquierda/Derecha - Modos",
    "Sinistra/Destra - Modalità",
    "Esquerda/Direita - Modos",
];

/// *Up/Down - Classes* in the 6 languages (`0x1008587c` and `0x10086044`; screen 38).
pub const CLASS_FOOTER: [&str; 6] = [
    "Up/Down - Classes",
    "Haut/Bas - Classes",
    "Auf/Ab - Klassen",
    "Arriba/Abajo - Clases",
    "Su/Giù - Classi",
    "Setas Acima/Abaixo - Classes",
];

/// The two footer texts of a screen. `None` = the screen does not write that side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footer {
    /// The left text (`FUN_100105d0` at y 462; x 30, or x 95 on screen 21).
    pub left: Option<&'static str>,
    /// The right text, right-aligned at x 610 (`FUN_10012560`).
    pub right: Option<&'static str>,
}

impl Menus {
    /// Which footer the drawing of the current screen writes, in the current language
    /// (`DAT_1024f0c0`). Most screens use *Up/Down - Move Menu* on the left and *Enter - Select* on
    /// the right; the exceptions are below. All the drawings were read (the calls to
    /// `FUN_10012560`): the screens without a case here write that pair, or the app draws their
    /// footer (4/7/11/14/17/27 in `select_car`, 18/16/40 in `select_track`, 9/12 in `email`, 29/34/35
    /// in `trophies`).
    pub fn footer(&self) -> Footer {
        let i = (self.options.language as usize).min(5);
        let line = self.block().selected;
        let shift = Some(FOOTER_MOVE[i]);
        let right = match self.screen {
            // Screen 16, on the *Duration* line (`0x10053ae0`): `"%s/%s - %s"` = *Left/Right -
            // Select*.
            LE_MANS_TRACK if line == 2 => Some(FOOTER_LR_CHOOSE[i]),
            VIDEO_OPTIONS if line == 3 => Some(FOOTER_CHOOSE[i]),
            VIDEO_OPTIONS => Some(FOOTER_LR_CHOOSE[i]),
            SOUND_OPTIONS => {
                let s = &self.options.sound;
                let n = s.devices.len();
                match line {
                    // Line 7 (improvement) is a list, with or without devices.
                    7 => Some(FOOTER_LR_CHOOSE[i]),
                    6 if n == 0 => Some(FOOTER_CHOOSE[i]),
                    _ if n == 0 => None,
                    0 if n > 1 => Some(FOOTER_LR_CHOOSE[i]),
                    1 if s.device().is_some_and(|d| d.has_3d) => Some(FOOTER_LR_CHOOSE[i]),
                    5 | 6 => Some(FOOTER_LR_CHOOSE[i]),
                    2..=4 => Some(FOOTER_LR_INCREASE[i]),
                    // O *Back* (o 7 do original).
                    8 => Some(FOOTER_CHOOSE[i]),
                    _ => None,
                }
            }
            SET_KEYS if self.waiting_key.is_some() => {
                return Footer {
                    left: None,
                    right: None,
                };
            }
            // Screens 15, 30, 31 and 33 write their own footers (in the app).
            STANDINGS | SEASON_RESULTS | LE_MANS_RESULTS | TELEMETRY => {
                return Footer {
                    left: None,
                    right: None,
                }
            }
            SET_KEYS => Some(FOOTER_CHANGE_KEY[i]),
            // Screen 26 (`0x1003e7e4..0x1003e848`): *Left/Right - Next/Previous* at (30, 462) is
            // drawn by the app.
            TIME_ATTACK_TRACK => {
                return Footer {
                    left: None,
                    right: Some(FOOTER_CHOOSE[i]),
                };
            }
            // Screen 32 (`FUN_1003a700`): only *Enter - Select* on the right; *Left/Right -
            // Previous/Next* of line 0 is drawn by the app.
            crate::select_track_demo::SELECT_TRACK_DEMO => {
                return Footer {
                    left: None,
                    right: Some(FOOTER_CHOOSE[i]),
                };
            }
            // *Back* with *install* (9 in the original; 14 with the improvements). Without
            // *install*, *Back* shows *Left/Right* (a defect of the original, which only tests 9).
            VIDEO_DETAIL
                if self.options.install && line == ITEMS_VIDEO_DETAIL_WITH_INSTALL.len() - 1 =>
            {
                Some(FOOTER_CHOOSE[i])
            }
            VIDEO_DETAIL => Some(FOOTER_LR_CHOOSE[i]),
            // Screen 3 (`FUN_1002f330`, `switch (DAT_101f1ba0)`): line 0 (the controller list) and
            // line 3 (*Force Feedback*, only with `+0x202a0`) give `"%s/%s - %s"` = *Left/Right -
            // Select*; line 2 (*Calibrate*) gives *Enter - Select* only with `+0x20298` (analog);
            // lines 1 and 4 *Enter - Select*. Without the condition the right side stays empty. In the
            // improved lists, by the kind of the line.
            CONTROLLER_OPTIONS => match self.selected_control_line() {
                Some(ControlLine::Controller | ControlLine::ActiveDevice) => Some(FOOTER_LR_CHOOSE[i]),
                Some(ControlLine::Calibrate) if self.options.edited_map().analog => {
                    Some(FOOTER_CHOOSE[i])
                }
                Some(ControlLine::ForceFeedback) if self.options.available_ffb => {
                    Some(FOOTER_LR_CHOOSE[i])
                }
                Some(ControlLine::Calibrate | ControlLine::ForceFeedback) => None,
                _ => Some(FOOTER_CHOOSE[i]),
            },
            // Screen 37 (`FUN_1002ea50`): no *Up/Down - Move Menu*; on the right *Enter - Select* on
            // *Back* (`DAT_101f7348 == 4`) and `"%s/%s - %s"` = *Left/Right - Increase/Decrease* on
            // the bars.
            CALIBRATION => {
                return Footer {
                    left: None,
                    right: Some(if line == 4 { FOOTER_CHOOSE[i] } else { FOOTER_LR_INCREASE[i] }),
                };
            }
            // Screen 20 (`DrawSaveGameMenu` `0x10044c60`): only `"Esc - %s"` (Back) at (610, 462).
            SAVE_GAME_LIST => {
                return Footer {
                    left: None,
                    right: Some(FOOTER_ESC_RETURN[i]),
                };
            }
            DRIVER_HISTORY_PROGRESS => {
                return Footer {
                    left: Some(FOOTER_CYCLE[i]),
                    right: Some(FOOTER_RETURN[i]),
                };
            }
            // Screen 22 (`FUN_1003fe50`): only writes the right side.
            REPLAYS => {
                return Footer {
                    left: None,
                    right: Some(FOOTER_CHOOSE[i]),
                };
            }
            // Screen 38 (`DrawLapRecords`, `0x10043d6c..0x10043dd9`): *Left/Right - Modes* on the
            // left and *Up/Down - Classes* on the right.
            LAP_RECORDS => {
                return Footer {
                    left: Some(MODE_FOOTER[i]),
                    right: Some(CLASS_FOOTER[i]),
                };
            }
            _ => Some(FOOTER_CHOOSE[i]),
        };
        Footer {
            left: shift,
            right,
        }
    }
}

//
// 10. The application: menus and race together
//

/// The application: menus and race in the same context. The original closes the frontend and
/// reloads everything on each switch between menus and race; here both stay alive (improvement).
#[derive(Debug, Clone, PartialEq)]
pub struct Application {
    /// The menus (the state machine).
    pub menus: Menus,
    /// How many frames this application has run (not reset when switching between menus and race).
    pub frames: u64,
    /// How many times the race gate opened in this application.
    pub races: u32,
}

impl Default for Application {
    fn default() -> Self {
        Self {
            menus: Menus::new(),
            frames: 0,
            races: 0,
        }
    }
}

impl Application {
    /// Starts the application (the menus, on screen 0).
    pub fn start() -> Self {
        Self::default()
    }

    /// One frame: with the gate open the menus do not run (the race runs in the host); otherwise
    /// the update of the current screen.
    pub fn run_step(&mut self, input: Input) -> Vec<Request> {
        self.step_with_keys(input, false, false)
    }

    /// A frame with ←/→ held (see [`Menus::step_with_keys`]).
    pub fn step_with_keys(
        &mut self,
        input: Input,
        left: bool,
        right: bool,
    ) -> Vec<Request> {
        self.frames += 1;
        if self.menus.game.state == Door::Race {
            return Vec::new();
        }
        let p = self.menus.step_with_keys(input, left, right);
        if self.menus.game.state == Door::Race {
            self.races += 1;
        }
        p
    }

    /// Whether a race is running.
    pub fn in_race(&self) -> bool {
        self.menus.game.state == Door::Race
    }

    /// The race ended: closes the gate. The menus (screen, selection, options) stay as they were.
    pub fn finish_race(&mut self) {
        self.menus.game.state = Door::Menus;
    }

    /// The UI scale (`ConfigVideo`): multiplies the 640×480 coordinates.
    pub fn ui_scale(&self) -> f32 {
        self.menus.options.video.ui_scale()
    }

    /// The state as text.
    pub fn report(&self) -> String {
        format!(
            "lm24 frontend\nframes {}\nraces in this application {}\n{}",
            self.frames,
            self.races,
            self.menus.report()
        )
    }
}

/// Reads the calendar (`Data\Frontend\lmcds.dat`) of the installation. `None` when the installation
/// or the file is missing.
pub fn install_calendar() -> Option<[Season; 2]> {
    let root = game_dir::root();
    if !game_dir::exists(&root) {
        return None;
    }
    let f = game_dir::data_dir(&root).join("Frontend").join("lmcds.dat");
    Championship::read_calendar(f).ok()
}

// Screen 33, Telemetry (`FUN_10049e80` / `FUN_1004a0a0`): what the test race recorded, shown as a
// track map or statistics (left) and a speed profile or G diagram (right).

/// How many `int` each telemetry array has (`0x800` bytes).
pub const TELEMETRY_SAMPLES: usize = 0x200;
/// Maximum of samples (`+0x210b8` is cut to `0x1ff` by the drawing).
pub const TELEMETRY_SAMPLE_MAXIMUM: i32 = 0x1ff;
/// Minimum of samples for `frontend_init` to open 33 (`+0x210b8 < 0xb` goes back to 14/17).
pub const TELEMETRY_SAMPLE_MINIMUM: i32 = 0xb;
/// The *Test Car* track of 14 (`0x20c7c == 4`): the map is sprite 23 and the marker has radius 4.
pub const TEST_CAR_14_TRACK: u32 = 4;
/// The corner of the *Speed Profile* graph (`FUN_100492e0(0x17c, 0x9b)`).
pub const PROFILE_X: i32 = 0x17c;
/// See [`PROFILE_X`].
pub const PROFILE_Y: i32 = 0x9b;
/// The axis width of the *Speed Profile* (`0xdc`).
pub const WIDTH_PROFILE: i32 = 0xdc;
/// The height of the *Speed Profile* (`0xaf`): 1 px per stored speed unit (= 2 km/h).
pub const HEIGHT_PROFILE: i32 = 0xaf;
/// The centre of the *G Diagram* (`0x1e0`, `0xff`) and the disc radius (`0x6e`).
pub const G_CENTER: (i32, i32) = (0x1e0, 0xff);
/// See [`G_CENTER`].
pub const G_RADIUS: i32 = 0x6e;
/// The scale of the *G Diagram*: 1/128 (`[0x1006fb9c]`, after `(v − 0x80) × 80`).
pub const G_SCALE: f64 = 0.0078125;
/// Speed of the right slide: `ftol(±255 / fps)` per frame; at 30 fps = 8.
pub const ALPHA_PER_TELEMETRY_SECOND: f32 = 8.0 * 30.0;
/// Maximum shift of the left panel (`sin(angle) × 300`, `0x1006fba0`).
pub const TELEMETRY_DEVIATION: f32 = 300.0;

/// The texts of screen 33 by language (EN, FR, DE, ES, IT, PT), from the pointer tables of
/// `frontend.dll`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TelemetryText {
    /// *Speed*.
    Speed,
    /// *Lat Accn*.
    LatAccn,
    /// *Long Accn*.
    LongAccn,
    /// *Toggle Graphs/Stats*.
    ToggleGraphsStats,
    /// *Move Forward/Back*.
    MoveForwardBack,
    /// *Speed Profile*.
    SpeedProfile,
    /// *G Diagram*.
    GDiagram,
    /// *Distance*.
    Distance,
    /// *Lap* (followed by the number: `"%s %d"`).
    Lap,
    /// *Left*.
    Left,
    /// *Right*.
    Right,
    /// *Up/Down*.
    UpDown,
    /// *Enter*.
    Enter,
    /// *Next*.
    Next,
}

impl TelemetryText {
    /// The text in `language` (0..5; clamped to 5).
    pub fn at(self, language: u8) -> &'static str {
        let t: [&str; 6] = match self {
            Self::Speed => [
                "Speed",
                "Vitesse",
                "Geschwind.",
                "Velocidad",
                "Velocità",
                "Velocidade",
            ],
            Self::LatAccn => [
                "Lat Accn",
                "Accn Lat",
                "Querbeschl.",
                "Acel Lat",
                "Acc Lat",
                "Acel. Lat",
            ],
            Self::LongAccn => [
                "Long Accn",
                "Accn Long",
                "Längsbeschl.",
                "Acel Long",
                "Acc Long",
                "Acel. Long",
            ],
            Self::ToggleGraphsStats => [
                "Toggle Graphs/Stats",
                "Alterner Graphes/Stats",
                "Grafik/Statistik umschalten",
                "Alternar gráficos/estados",
                "Scegli Grafici/Dati",
                "Alternar Gráficos/Estatísticas",
            ],
            Self::MoveForwardBack => [
                "Move Forward/Back",
                "Avancer/Reculer",
                "Vorwärts/Rückwärts",
                "Avanzar/Retrasar",
                "Movimento Avanti/Indietro",
                "Seguir em Frente/Atrás",
            ],
            Self::SpeedProfile => [
                "Speed Profile",
                "Profil de Vitesse",
                "Geschwind.",
                "Perfil de velocidad",
                "Profilo di Velocità",
                "Perfil de Velocidade",
            ],
            Self::GDiagram => [
                "G Diagram",
                "Diagramme G",
                "Beschleunigung",
                "Diagrama G",
                "Diagramma dei G",
                "Diagrama G",
            ],
            Self::Distance => [
                "Distance",
                "Distance",
                "Strecke",
                "Distancia",
                "Distanza",
                "Distância",
            ],
            Self::Lap => ["Lap", "Tour", "Runde", "Vuelta", "Giro", "Volta"],
            Self::Left => [
                "Left",
                "Gauche",
                "Links",
                "Izquierda",
                "Sinistra",
                "Esquerda",
            ],
            Self::Right => ["Right", "Droite", "Rechts", "Derecha", "Destra", "Direita"],
            Self::UpDown => [
                "Up/Down",
                "Haut/Bas",
                "Auf/Ab",
                "Arriba/Abajo",
                "Su/Giù",
                "Setas Acima/Abaixo",
            ],
            Self::Enter => [
                "Enter",
                "Entrée",
                "Eingabetaste",
                "Aceptar",
                "Invio",
                "Entrar",
            ],
            Self::Next => ["Next", "Suite", "Vor", "Siguiente", "Avanti", "Seguinte"],
        };
        t[(language as usize).min(5)]
    }
}

/// A telemetry sample (position `i` of the 4 arrays).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TelemetrySample {
    /// `+0x220bc + 4i`: the speed (shown as `× 2` in km/h).
    pub speed: i32,
    /// `+0x218bc + 4i`: lateral acceleration, with offset `0x80`.
    pub lateral: i32,
    /// `+0x210bc + 4i`: longitudinal acceleration, with offset `0x80`.
    pub longitudinal: i32,
    /// `+0x228bc + 4i`: the index of the position on the track (the map table).
    pub position: i32,
}


/// The telemetry of the last test race. The arrays have [`TELEMETRY_SAMPLES`] positions; missing
/// values read as 0.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TelemetryData {
    /// `+0x210b4`: track positions per lap.
    pub positions_per_lap: i32,
    /// `+0x210b8`: how many samples (cut to `0x1ff` by the drawing).
    pub samples: i32,
    /// `+0x210bc`: longitudinal acceleration.
    pub longitudinal: Vec<i32>,
    /// `+0x218bc`: lateral acceleration.
    pub lateral: Vec<i32>,
    /// `+0x220bc`: speed.
    pub speed: Vec<i32>,
    /// `+0x228bc`: track position.
    pub position: Vec<i32>,
}

/// A piece of the *Speed Profile*: `(abscissa, speed)` of two consecutive samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileSegment {
    /// Abscissa of sample `k`.
    pub x0: i32,
    /// Stored speed of sample `k`.
    pub v0: i32,
    /// Abscissa of sample `k + 1`.
    pub x1: i32,
    /// Stored speed of sample `k + 1`.
    pub v1: i32,
}

/// What `FUN_100492e0` draws in the *Speed Profile*, without pixels (abscissas in position units;
/// the screen uses `x × 0xdc / total`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpeedProfile {
    /// The abscissas of every sample (`DAT_101ec1c0`).
    pub abscissas: Vec<i32>,
    /// The axis length (`DAT_101ec1a4`): `min(x[n − 5], 2 × positions per lap)`.
    pub total: i32,
    /// The pieces of the yellow line (`0xdddd00`).
    pub segments: Vec<ProfileSegment>,
    /// The vertical lap lines: `(abscissa, number)`, with the text *Lap n*.
    pub laps: Vec<(i32, u8)>,
}

fn value_of(v: &[i32], i: usize) -> i32 {
    v.get(i).copied().unwrap_or(0)
}

/// The polar angle from `(x1, y1)` to `(x2, y2)` in `[0, 2π)` (`FUN_10049060`).
fn angle_between(x1: i32, y1: i32, x2: i32, y2: i32) -> f32 {
    let (dx, dy) = (x2 - x1, y2 - y1);
    let d = f64::from(dx * dx + dy * dy).sqrt();
    if d == 0.0 {
        return 0.0;
    }
    let a = (f64::from(dy) / d).asin();
    if x2 < x1 {
        (std::f64::consts::PI - a) as f32
    } else if (a as f32) < 0.0 {
        (a + std::f64::consts::TAU) as f32
    } else {
        a as f32
    }
}

impl TelemetryData {
    /// The number of samples as the drawing uses it (cut to `0x1ff`, never negative).
    pub fn sample_number(&self) -> i32 {
        self.samples.clamp(0, TELEMETRY_SAMPLE_MAXIMUM)
    }

    /// Data from samples.
    pub fn from_samples(positions_per_lap: i32, samples: &[TelemetrySample]) -> Self {
        let n = samples.len().min(TELEMETRY_SAMPLES);
        let mut d = TelemetryData {
            positions_per_lap,
            samples: n as i32,
            longitudinal: vec![0; TELEMETRY_SAMPLES],
            lateral: vec![0; TELEMETRY_SAMPLES],
            speed: vec![0; TELEMETRY_SAMPLES],
            position: vec![0; TELEMETRY_SAMPLES],
        };
        for (i, a) in samples.iter().take(n).enumerate() {
            d.longitudinal[i] = a.longitudinal;
            d.lateral[i] = a.lateral;
            d.speed[i] = a.speed;
            d.position[i] = a.position;
        }
        d
    }


    /// The speed shown (km/h) at sample `i`: the stored value `<< 1`.
    pub fn shown_speed(&self, i: usize) -> i32 {
        value_of(&self.speed, i) << 1
    }

    /// The lateral acceleration shown at sample `i`: `value − 0x80`.
    pub fn lateral_shown(&self, i: usize) -> i32 {
        value_of(&self.lateral, i) - 0x80
    }

    /// The longitudinal acceleration shown at sample `i`: `value − 0x80`.
    pub fn shown_longitudinal(&self, i: usize) -> i32 {
        value_of(&self.longitudinal, i) - 0x80
    }

    /// The abscissas of the *Speed Profile* (`DAT_101ec1c0`, first loop of `FUN_100492e0`): the
    /// track position plus one lap (`+0x210b4`) for each crossing of the finish line.
    pub fn abscissas(&self) -> Vec<i32> {
        let l = self.positions_per_lap;
        let p = |i: usize| value_of(&self.position, i);
        // `*(+0x228b8 + 4i)`: with `i = 0` reads the last `int` of the speed array.
        let ant = |i: usize| {
            if i == 0 {
                value_of(&self.speed, TELEMETRY_SAMPLES - 1)
            } else {
                p(i - 1)
            }
        };
        let mut x = vec![0; TELEMETRY_SAMPLES];
        let mut inside = false;
        let mut laps = 0;
        for (i, xi) in x.iter_mut().enumerate() {
            let in_meta = (0..10).contains(&p(i)) && l - 5 < ant(i);
            if inside && i != 0 && p(i) < 10 && l - 5 < ant(i) {
                laps += 1;
            }
            // `LAB_100494c4`: starts (first sample or finish line).
            if i == 0 || in_meta {
                inside = true;
            }
            if inside {
                // `LAB_100494d2`: going backwards over the line switches it off.
                if l - 5 < p(i) && ant(i) < 10 {
                    inside = false;
                    *xi = l * laps;
                } else {
                    *xi = l * laps + p(i);
                }
            } else {
                *xi = l * laps;
            }
        }
        x
    }

    /// The axis length (`DAT_101ec1a4`) from the abscissas.
    pub fn profile_total(&self, x: &[i32]) -> i32 {
        let n = self.sample_number();
        let last = if n >= 5 {
            value_of(x, (n - 5) as usize)
        } else {
            0
        };
        last.min(self.positions_per_lap * 2)
    }

    /// What the *Speed Profile* draws (second loop of `FUN_100492e0`).
    pub fn speed_profile(&self) -> SpeedProfile {
        let x = self.abscissas();
        let total = self.profile_total(&x);
        let n = self.sample_number();
        let mut segments = Vec::new();
        let mut laps = Vec::new();
        let mut b = false;
        let mut c: u8 = 0;
        let p = |i: usize| value_of(&self.position, i);
        for k in 0..((n - 6).max(0) as usize) {
            if !(x[k + 1] < total && total > 0) {
                continue;
            }
            segments.push(ProfileSegment {
                x0: x[k],
                v0: value_of(&self.speed, k),
                x1: x[k + 1],
                v1: value_of(&self.speed, k + 1),
            });
            if b && p(k + 1) < 10 && 0xfa < p(k) {
                c = c.wrapping_add(1);
                laps.push((x[k + 1], c));
            }
            let i1 = p(k + 1);
            let skip = if !(1..=9).contains(&i1) {
                !b
            } else {
                b = true;
                false
            };
            if !skip && 0xff < i1 && p(k) < 10 {
                b = false;
            }
        }
        SpeedProfile {
            abscissas: x,
            total,
            segments,
            laps,
        }
    }

    /// The points of the *G Diagram* (`FUN_100498f0`, first loop), `(x = lateral, y =
    /// longitudinal)` in pixels relative to the centre: `ftol((v − 0x80) × 80 / 128)`.
    pub fn g_points(&self) -> Vec<(i32, i32)> {
        let scale = |v: i32| -> i32 {
            let e = (f64::from((v - 0x80) * 80) * G_SCALE) as i32;
            if e <= -0x50 || e >= 0x50 {
                0
            } else {
                e
            }
        };
        (0..TELEMETRY_SAMPLES)
            .map(|i| {
                (
                    scale(value_of(&self.lateral, i)),
                    scale(value_of(&self.longitudinal, i)),
                )
            })
            .collect()
    }

    /// The outline of the *G Diagram* (`FUN_10049150`): the convex hull, starting at the point with
    /// the lowest `y` and moving by increasing polar angle.
    pub fn g_outline(&self) -> Vec<(i32, i32)> {
        let n = self.sample_number() as usize;
        if n == 0 {
            return Vec::new();
        }
        let pts = self.g_points();
        let mut lat: Vec<i32> = pts.iter().map(|p| p.0).collect();
        let mut lon: Vec<i32> = pts.iter().map(|p| p.1).collect();
        for i in 1..n {
            if lon[i] < lon[0] {
                lon.swap(i, 0);
                lat.swap(i, 0);
            }
        }
        let mut k = 0;
        let mut last = 0.0f32;
        loop {
            let mut best = 400.0f32;
            let mut idx = 0;
            for j in 0..n {
                if j != k {
                    let a = angle_between(lat[k], lon[k], lat[j], lon[j]);
                    if a < best && last <= a {
                        best = a;
                        idx = j;
                    }
                }
            }
            last = best;
            if idx == 0 {
                break;
            }
            k += 1;
            if k >= n {
                k = n - 1;
                break;
            }
            lon.swap(k, idx);
            lat.swap(k, idx);
        }
        (0..=k).map(|i| (lat[i], lon[i])).collect()
    }
}

/// The repeat delay of ←/→ on screen 33: that of the *Back* item of the builder `FUN_1004a9f0`
/// (0.1 s), which `FUN_1001aa00` compares with `_DAT_101e2930` (`+= 1/fps` per frame).
pub const TELEMETRY_ARROW_DELAY: f32 = 0.1;

/// The state of screen 33: the cursor, the two panels and the two animations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TelemetryState {
    /// The sample shown (`DAT_101e8d80`).
    pub cursor: i32,
    /// The left panel shows the map (otherwise the statistics).
    pub visible_map: bool,
    /// The right panel shows the speed profile (otherwise the G diagram).
    pub visible_profile: bool,
    /// The marker (and the cursor line) are lit at this moment of the blink.
    pub lit_marker: bool,
    /// Seconds since the last blink.
    pub time_of_blinks: f32,
    /// The left animation is running (`DAT_101e2e40`).
    pub left_active: bool,
    /// The left animation is moving out (`DAT_101ee1e0`, up to `π/2`).
    pub left_exiting: bool,
    /// The angle of the left animation (`DAT_101e2e34`).
    pub angle: f32,
    /// The shift in pixels of the left panel (`DAT_101e2e4c`).
    pub deviation: i32,
    /// The right curtain is running (`DAT_101e2e44`).
    pub right_active: bool,
    /// The strength of the curtain (`DAT_101e2e54`, 5..250).
    pub alpha: f32,
    /// The direction of the curtain (`DAT_101a9234`: +1 up, −1 down).
    pub sense: i32,
    /// Seconds since the last ←/→ step (`_DAT_101e2930` of `FUN_1001aa00`): with the arrow held
    /// the cursor moves again when it reaches the item delay (0.1 s).
    pub arrow_time: f32,
}

impl Default for TelemetryState {
    fn default() -> Self {
        Self {
            cursor: 0,
            visible_map: true,
            visible_profile: true,
            lit_marker: true,
            time_of_blinks: 0.0,
            left_active: false,
            left_exiting: false,
            angle: 0.0,
            deviation: 0,
            right_active: false,
            alpha: 5.0,
            arrow_time: 0.0,
            sense: 1,
        }
    }
}

/// The screen `frontend_init` goes to after a type 0 race (`0x10019d00..0x10019d9c`): `+0x20c78 ==
/// 0` → 18; `+0x210b8 < 0xb` → 14 (or 17 with track 7); otherwise 33.
pub fn screen_after_test_race(c78: u32, samples: i32, stage: u8) -> u8 {
    if c78 == 0 {
        SELECT_TRACK
    } else if samples < TELEMETRY_SAMPLE_MINIMUM {
        if stage == 0x19 {
            CAR_SETUP_17
        } else {
            VIEW_CAR
        }
    } else {
        TELEMETRY
    }
}

/// How many lines screen 31 lists (`FUN_10056b80`: 24 `int` from `+0x20d44`).
pub const LE_MANS_RESULT_LINES: usize = 24;

impl Menus {
    /// Screen 30 (*Season Results*, update `FUN_10052bd0`): 1 hidden item (*Back*). Enter and
    /// Escape count: on Esc `FUN_1001aa00` sets the selection to `items - 1` = 0 (the constructor
    /// `FUN_10053730` has 1 item) and plays sound `0xb`. If the player is the champion it goes to
    /// 34 (in the Endurance, with a player team `< 0x14`, `DAT_1024e1cc` is also set: the 3rd of
    /// the [`Championship::extra_offers`]); otherwise, the promised team (13 after the
    /// *End of Season* notice, [`Menus::open_end_of_season_notice`]; leaving with Esc, the notice
    /// does not wait) or the inbox decides the next screen.
    fn season_result_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Confirm => {}
            Input::Return => p.push(Request::Sound(ESCAPE_SOUND)),
            _ => return,
        }
        let champion = self
            .campaign
            .sorted_standings()
            .first()
            .is_some_and(|(_, s)| s.team_id == self.campaign.player_team);
        if champion {
            if self.campaign.region == 1 && (self.campaign.player_team as i8) < 0x14 {
                self.campaign.extra_offers[2] = true;
            }
            p.extend(self.go_to(SPRINT_TROPHY));
            return;
        }
        let region = self.campaign.region;
        let k = self.campaign.mut_career();
        k.round = 0;
        k.player_team = 0;
        if let Some(new) = k.promised_team.take() {
            k.player_team = new;
            let exist = self.teams_that_exist.clone();
            self.campaign.draw_grid(&exist, &mut self.game.attract_prng);
            // The Esc that left 30 is still down (`DAT_1024e714` only sets with `eee84`), and the
            // 5 s loop does not even start.
            if e == Input::Return {
                p.extend(self.go_to(CHAMPIONSHIP_SEASON));
            } else {
                self.open_end_of_season_notice();
            }
        } else if self
            .campaign
            .emails
            .iter()
            .any(|m| m.class == 0 || m.class == 6)
        {
            // `FUN_10052bd0`: `DAT_101f9930 = 0xc` with `DAT_101ef624 = 0` -> 12 opens on the list.
            p.extend(self.go_to(EMAIL_LIST));
        } else {
            self.campaign.new_season(region, &mut self.game.attract_prng);
            p.extend(self.go_to(MAIN_MENU));
        }
    }

    /// Screen 31 (*Le Mans Results*, update `FUN_10056af0`): 1 hidden item; Enter goes to 35.
    /// Escape too: `FUN_1001aa00` (outside screens 9/12/36) plays sound `0xb`, fires event 1 and
    /// sets the selection to `items - 1`, which with the single item of the constructor
    /// `FUN_10057010` (`0x101f63cc = 1`) is the 0 the update accepts, as on 35.
    fn le_man_result_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Confirm => {}
            Input::Return => p.push(Request::Sound(ESCAPE_SOUND)),
            _ => return,
        }
        p.extend(self.go_to(TROPHY_LE_MANS));
    }

    /// **Opens the *End of Season* notice** (screen 30 with a promised team, `FUN_10052bd0`, and
    /// the *Yes* of *Skip to Next Season?*, `FUN_1004e9f0`). The original sets
    /// `DAT_101f9930 = 0xd`, draws **once** the background `DAT_1024ff40 + 0x3b4` (id 79, `lose`)
    /// and the text box `FUN_100109c0(0x777777, "End of Season", 0x32, 0x168, 2)`, flips the screen
    /// and stays in a loop that only reads the keyboard (`FUN_1002abe0`) and flips until
    /// `timeGetTime` moves **5000 ms** or **Esc** is down (`DAT_101eee84`, key 1 of the table
    /// `DAT_101eee80`). Only then does screen 13 run. The Esc that cuts the loop does not reach 13:
    /// the next `FUN_1001b760` already sees it pressed on the previous frame (`DAT_1024e7c4`).
    pub fn open_end_of_season_notice(&mut self) {
        self.end_of_season_notice = Some(0.0);
    }

    /// The *End of Season* clock: `dt` seconds of this frame; at **5 s** it closes and goes to 13.
    pub fn advance_end_of_season_notice(&mut self, dt: f32) -> Vec<Request> {
        let Some(t) = self.end_of_season_notice.as_mut() else {
            return Vec::new();
        };
        *t += dt;
        if *t < 5.0 {
            return Vec::new();
        }
        self.close_end_of_season_notice()
    }

    fn close_end_of_season_notice(&mut self) -> Vec<Request> {
        self.end_of_season_notice = None;
        self.go_to(CHAMPIONSHIP_SEASON)
    }

    /// Opens screen 33 with this data.
    pub fn open_telemetry(&mut self, data: TelemetryData) -> Vec<Request> {
        self.telemetry = data;
        self.go_to(TELEMETRY)
    }


    /// After the demo (`0x10019b4f`): with `+0x209d8 == 8` (*attract*) the screen becomes 0.
    pub fn after_demo(&mut self) -> Vec<Request> {
        if self.game.session_kind != 8 {
            return Vec::new();
        }
        self.go_to(MAIN_MENU)
    }

    /// After the test race (session type 0): goes to the screen the original chooses
    /// ([`screen_after_test_race`]) with the race telemetry.
    pub fn after_test_race(&mut self, data: TelemetryData) -> Vec<Request> {
        if self.game.session_kind != 0 {
            return Vec::new();
        }
        let destination = screen_after_test_race(
            self.game.fields.c78,
            data.samples,
            self.campaign.stage,
        );
        self.telemetry = data;
        self.go_to(destination)
    }

    /// The update of screen 33 (`FUN_10049e80`): Enter/Escape leave; ←/→ move the cursor; ↑
    /// switches the left panel and ↓ the right one.
    fn telemetry_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Return | Input::Confirm => {
                if e == Input::Return {
                    p.push(Request::Sound(ESCAPE_SOUND));
                }
                self.exit_from_telemetry(p);
            }
            Input::Left => {
                let s = &mut self.telemetry_state;
                s.cursor = (s.cursor - 1).max(0);
                s.lit_marker = true;
                s.arrow_time = 0.0;
            }
            Input::Right => {
                let x = self.telemetry.abscissas();
                let total = self.telemetry.profile_total(&x);
                let s = &mut self.telemetry_state;
                if value_of(&x, (s.cursor + 1) as usize) < total {
                    s.cursor += 1;
                }
                s.lit_marker = true;
                s.arrow_time = 0.0;
            }
            Input::Top => {
                let s = &mut self.telemetry_state;
                s.left_active = true;
                s.left_exiting = true;
            }
            Input::Low => self.telemetry_state.right_active = true,
            Input::Nothing => {}
        }
    }

    /// Leaving 33 (`FUN_10049e80`): back to the team e-mail of the tested car, or to the e-mail
    /// list with track 7 (the 24 Hours).
    pub fn exit_from_telemetry(&mut self, p: &mut Vec<Request>) {
        let car = self.game.player_car;
        let emails = &self.campaign.emails;
        let found = emails.iter().position(|e| u32::from(e.team) == car);
        let last = emails.len().saturating_sub(1);
        let destination = if self.game.track_number == 7 {
            self.campaign.selected = found.unwrap_or(last);
            EMAIL_LIST
        } else {
            self.campaign.selected = found.unwrap_or(last.min(0x32));
            EMAIL
        };
        p.extend(self.go_to(destination));
        self.previous = TELEMETRY;
        // Only 12 reads the `0x21` (the 24 Hours screen 9 does not).
        self.email_from_telemetry = destination == EMAIL;
    }

    /// Advances the animations and the blink of screen 33 by `dt` seconds
    /// (`0x1004a248..0x1004a373`): the blink toggles every 0.5 s; the panels change halfway through
    /// their animation.
    pub fn advance_telemetry(&mut self, dt: f32) {
        if self.screen != TELEMETRY {
            return;
        }
        let s = &mut self.telemetry_state;
        s.arrow_time += dt;
        s.time_of_blinks += dt;
        if s.time_of_blinks > 0.5 {
            s.lit_marker = !s.lit_marker;
            s.time_of_blinks = 0.0;
        }
        if s.left_active {
            s.angle += std::f32::consts::TAU * dt;
            s.deviation = (s.angle.sin() * TELEMETRY_DEVIATION) as i32;
            if s.left_exiting {
                if s.angle > std::f32::consts::FRAC_PI_2 {
                    s.left_exiting = false;
                    s.visible_map = !s.visible_map;
                }
            } else if s.angle > std::f32::consts::PI {
                s.left_active = false;
                s.angle = 0.0;
                s.deviation = 0;
            }
        }
        if s.right_active {
            s.alpha += s.sense as f32 * ALPHA_PER_TELEMETRY_SECOND * dt;
            if s.alpha >= 250.0 {
                s.alpha = 250.0;
                s.visible_profile = !s.visible_profile;
                s.sense = -1;
            } else if s.alpha < 6.0 {
                s.alpha = 5.0;
                s.sense = 1;
                s.right_active = false;
            }
        }
    }

    /// The strength of the right curtain (`DAT_101e2e54`, 5..250) while it runs.
    pub fn telemetry_curtain(&self) -> Option<u8> {
        let s = &self.telemetry_state;
        s.right_active.then_some(s.alpha as u8)
    }
}

/// How many saved games the list of screen 20 accepts (`DAT_101ecac0 < 0x1f`).
pub const SAVE_MAXIMUM: usize = 31;

/// How many replays the list of screen 22 accepts (`FUN_1003fe50`): 31, without counting *Empty*.
pub const REPLAY_MAXIMUM: usize = 31;

/// The longest name of an entry of the list of 22 (`_strncpy(…, 0x1e)`: 30 B, including the final
/// `0`).
pub const REPLAY_NAME_MAXIMUM: usize = 29;

/// A replay name without extension: `FUN_1003fe50` cuts at the first `'.'` and the entry has `0x1e`
/// bytes.
pub fn replay_name(file: &str) -> String {
    file
        .split('.')
        .next()
        .unwrap_or_default()
        .chars()
        .take(REPLAY_NAME_MAXIMUM)
        .collect()
}

impl Menus {
    /// Opens screen 22 (*Replays*) in a mode, with `previous` as the screen *Back* returns to.
    pub fn open_replays(&mut self, mode: ReplayMode, previous: u8) -> Vec<Request> {
        self.replay_mode = mode;
        let p = self.go_to(REPLAYS);
        self.previous = previous;
        p
    }

    /// The host's answer to [`Request::ReadReplays`]: the files of the folder (with or without
    /// extension), whether `replay.rac` exists and the *Empty* text.
    pub fn set_replays(&mut self, files: &[String], has_to_keep: bool, empty: &str) {
        let mut v: Vec<String> = files
            .iter()
            .take(REPLAY_MAXIMUM)
            .map(|f| replay_name(f))
            .collect();
        if self.replay_mode == ReplayMode::Keep {
            v.push(empty.to_string());
            self.replay_to_keep = has_to_keep;
        } else {
            self.replay_to_keep = false;
        }
        self.list_replays = v;
        self.hit_index();
    }

    /// The items of screen 22 (constructor `FUN_10040420`): one per entry (type 1, scale 0.5) and
    /// *Back* at the end.
    fn replay_items(&self) -> Vec<Item> {
        let mut v: Vec<Item> = (0..self.list_replays.len())
            .map(|i| Item {
                label: Label::Replay(i),
                action: Action::WithoutAction,
            })
            .collect();
        v.push(Item {
            label: Label::Fixed("Back"),
            action: Action::ReturnToPrevious,
        });
        v
    }

    /// The title of 22 (`FUN_10014630`): *View Lap Replay* / *View Race Replay* / *Save Replay*.
    pub fn replay_title(&self) -> &'static str {
        match self.replay_mode {
            ReplayMode::Lap => "View Lap Replay",
            ReplayMode::Race => "View Race Replay",
            ReplayMode::Keep => "Save Replay",
        }
    }

    /// Screen 22 does not draw the list (only the notice): save mode without `replay.rac`.
    pub fn replays_without_list(&self) -> bool {
        self.replay_mode == ReplayMode::Keep && !self.replay_to_keep
    }

    /// The line of the empty list of 20: *No Games To Load* (mode 0) / *No Games To Delete* (mode
    /// 3); never in save mode.
    pub fn empty_list_notice(&self) -> Option<&'static str> {
        if self.screen != SAVE_GAME_LIST || !self.saved_games.is_empty() {
            return None;
        }
        match self.save_mode {
            Some(SaveMode::Load) => Some("No Games To Load"),
            Some(SaveMode::Erase) => Some("No Games To Delete"),
            _ => None,
        }
    }

    /// The answer to [`Request::ReadGames`]: the list (at most [`SAVE_MAXIMUM`]); asks for the
    /// header of the selected game.
    pub fn set_games(&mut self, mut games: Vec<String>) -> Vec<Request> {
        games.truncate(SAVE_MAXIMUM);
        self.saved_games = games;
        let n = self.saved_games.len();
        let b = &mut self.blocks[SAVE_GAME_LIST as usize];
        b.selected = b.selected.min(n);
        self.request_header()
    }

    /// The answer to [`Request::ReadGameHeader`] (`DAT_101e2d6c`); `None` if the `.sav` cannot be
    /// read.
    pub fn set_header(&mut self, header: Option<String>) {
        self.save_header = header;
    }

    /// The request for the header of the selected game of 20 (empty if the selection is not a
    /// game).
    fn request_header(&self) -> Vec<Request> {
        let i = self.block().selected;
        self.saved_games
            .get(i)
            .map(|j| vec![Request::ReadGameHeader(j.clone())])
            .unwrap_or_default()
    }

    /// The notice of 22 and its `y` (`FUN_100111f0(0xea1212, text, 0x140, y, 2)`: `fontlarge`
    /// centred at `x = 320`): *No Lap Replays to View* / *No Race Replays to View* / *No Replay to
    /// Save*.
    pub fn replay_notice(&self) -> Option<(&'static str, f32)> {
        // Screen 20 without games (`FUN_100111f0(0xea1212, …, 0x140, 300, 2)`): same colour, font
        // and centre.
        if self.screen == SAVE_GAME_LIST {
            return self.empty_list_notice().map(|t| (t, 300.0));
        }
        if self.screen != REPLAYS {
            return None;
        }
        let only_back = self.list_replays.is_empty();
        match self.replay_mode {
            ReplayMode::Lap if only_back => Some(("No Lap Replays to View", 180.0)),
            ReplayMode::Race if only_back => Some(("No Race Replays To View", 180.0)),
            ReplayMode::Keep if !self.replay_to_keep => {
                Some(("No Race Replays to Save", 240.0))
            }
            _ => None,
        }
    }

    /// The update of screen 22 (`FUN_1003fb60`, after the generic navigation `FUN_1001aa00`). In
    /// the view modes Enter asks for playback; in save mode it opens the name.
    fn replay_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        let n = self.list_replays.len();
        match e {
            Input::Top | Input::Low => {
                self.navigate_list(e, p);
                return;
            }
            Input::Return => {
                self.mut_block().selected = n;
                p.push(Request::Sound(ESCAPE_SOUND));
            }
            Input::Confirm => {}
            _ => return,
        }
        let sel = self.block().selected;
        let e_back = sel >= n;
        let editing = self.save_name.take();
        if self.replay_mode != ReplayMode::Keep {
            if e_back {
                let a = self.previous;
                p.extend(self.go_to(a));
            } else {
                let race = self.replay_mode == ReplayMode::Race;
                let ext = if race { "rac" } else { "lap" };
                p.push(Request::SeeReplay {
                    race,
                    file: format!("{}.{ext}", self.list_replays[sel]),
                });
            }
            return;
        }
        if !self.replay_to_keep {
            let a = self.previous;
            p.extend(self.go_to(a));
            return;
        }
        match editing {
            None if e_back => {
                let a = self.previous;
                p.extend(self.go_to(a));
            }
            None => self.save_name = Some(self.list_replays[sel].clone()),
            Some(name) => {
                let replace = self
                    .list_replays
                    .iter()
                    .find(|r| r.eq_ignore_ascii_case(&name))
                    .cloned();
                if e_back {
                    let a = self.previous;
                    p.extend(self.go_to(a));
                }
                p.push(Request::KeepReplay { name, replace });
            }
        }
    }

    /// A character in the replay name (`FUN_1003fe50`): `'#'` deletes, `'~'` is ignored and the
    /// others are added up to 15. `'^'` saves.
    fn replay_char(&mut self, c: char) {
        let Some(name) = self.save_name.as_mut() else {
            return;
        };
        let n = name.chars().count();
        match c {
            '#' => {
                name.pop();
            }
            '^' | '~' => {}
            _ if n < 15 => name.push(c),
            _ => {}
        }
    }

    /// The host's answer to [`Request::KeepReplay`]: message 7 (*Replay Saved OK*) or 8 (*Save
    /// Replay Failed*), then back.
    pub fn kept_replay(&mut self, ok: bool) -> Vec<Request> {
        let mut p = self.show_message(if ok { 7 } else { 8 });
        if self.screen == REPLAYS {
            let a = self.previous;
            p.extend(self.go_to(a));
        }
        p
    }
}

/// The names of the saved games of the installation (`Data\Save\*.sav`, without extension, in
/// alphabetical order; at most [`SAVE_MAXIMUM`]).
pub fn install_saved_games() -> Vec<String> {
    let root = game_dir::root();
    let dir = game_dir::data_dir(&root).join("Save");
    let Ok(inputs) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = inputs
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sav")))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names.truncate(SAVE_MAXIMUM);
    names
}

//
// Tests
//

#[cfg(test)]
mod tests {
    use super::*;

    fn menus() -> Menus {
        Menus::new()
    }

    #[test]
    fn screen_16_has_five_items_and_opens_24_h_with_duration() {
        let mut m = Menus::default();
        m.go_to(LE_MANS_TRACK);
        assert_eq!(m.items().len(), 5);
        assert_eq!(m.block().selected, 3);
        m.mut_block().selected = 2;
        m.run_step(Input::Left);
        assert_eq!(m.duration_le_mans, 0, "stops at the end");
        for _ in 0..6 {
            m.run_step(Input::Right);
        }
        assert_eq!(m.duration_le_mans, 4);
        assert_eq!(m.items()[2].label, Label::Fixed("Duration 24 Hours"));
        m.mut_block().selected = 0;
        m.run_step(Input::Right);
        assert_eq!(m.items()[0].label, Label::Fixed("Qualify (3 Laps)"));
        m.mut_block().selected = 1;
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
        assert_eq!((m.game.session_kind, m.game.track_number), (5, 7));
        assert_eq!((m.game.fields.e44, m.game.fields.e54), (0x27_8d00, 1));
        m.go_to(LE_MANS_TRACK);
        m.run_step(Input::Return);
        assert_eq!(m.screen, MAIN_MENU, "Esc = last item");
    }

    #[test]
    fn new_season_draws_weather_and_two_career_night() {
        assert_eq!(round_weather(0, 10, 20, 30), 0);
        assert_eq!(round_weather(10, 10, 20, 30), 1);
        assert_eq!(round_weather(30, 10, 20, 30), 1);
        assert_eq!(round_weather(40, 10, 20, 30), 2);
        assert_eq!(round_weather(60, 10, 20, 30), 3);
        assert_eq!(round_weather(99, 10, 20, 30), 3);
        assert_eq!(
            [4, 5, 59, 60, 79, 80].map(|r| round_day_time(r, false)),
            [1, 0, 0, 2, 2, 3]
        );
        assert_eq!(
            [14, 15, 56, 57, 77, 78].map(|r| round_day_time(r, true)),
            [1, 0, 0, 2, 2, 3]
        );
        let mut m = Menus::default();
        for e in m.campaign.seasons.iter_mut() {
            for r in e.rounds.iter_mut() {
                r.p11 = 100;
                r.weather = 2;
            }
        }
        m.campaign.new_season(0, &mut m.game.attract_prng);
        assert!(m
            .campaign
            .seasons
            .iter()
            .all(|e| e.rounds.iter().all(|r| r.weather == 0)));
    }

    #[test]
    fn enter_in_40_writes_round_weather_in_game() {
        let mut m = Menus::default();
        m.campaign.seasons[0].rounds[0].weather = 2;
        m.go_to(NEXT_RACE);
        assert_eq!(m.game.weather, 2);
    }

    /// The *Race* of 40 (`FUN_100223f0`): the round condition in `+0x20e58`, the career in
    /// `+0x20c74` and, in the Sprint, `+0x20e68/6c/78` = 0.5/1/1.
    #[test]
    fn race_40_writes_round_condition_and_career() {
        for (region, kind) in [(0u8, 3u32), (1, 4)] {
            let mut m = Menus::default();
            m.campaign.region = region;
            m.campaign.seasons[region as usize].rounds[0] = Round {
                track: 5,
                hour: 43200,
                weather: 2,
                e44: 7,
                e58: 3,
                ..Round::default()
            };
            m.campaign.player_team = 9;
            m.campaign.standings = [5u8, 9, 2, 7]
                .iter()
                .map(|&t| Standing {
                    team_id: t,
                    points: 0,
                })
                .collect();
            m.go_to(NEXT_RACE);
            m.mut_block().selected = 1;
            let p = m.run_step(Input::Confirm);
            assert!(p.contains(&Request::OpenRace));
            let j = &m.game;
            assert_eq!(j.session_kind, kind);
            assert_eq!((j.fields.e44, j.fields.e58, j.qualifying_laps), (7, 3, 0));
            assert_eq!(j.players, u32::from(region));
            let sprint = OnePlayer {
                e78: 1,
                e6c: 1,
                e68: 0.5,
            };
            assert_eq!(j.one_player == sprint, region == 0);
        }
    }

    #[test]
    fn qualify_40_applies_round_and_opens_session() {
        for (region, kind) in [(0u8, 9u32), (1, 10)] {
            let mut m = Menus::default();
            m.campaign.region = region;
            m.campaign.seasons[region as usize].rounds[0] = Round {
                track: 5,
                hour: 43200,
                weather: 2,
                e44: 7,
                e54: 3,
                e58: 1,
                ..Round::default()
            };
            m.campaign.player_team = 9;
            m.campaign.standings = [5u8, 9, 2, 7]
                .iter()
                .map(|&t| Standing {
                    team_id: t,
                    points: 0,
                })
                .collect();
            m.game.fields.e54 = 77;
            m.go_to(NEXT_RACE);
            m.mut_block().selected = 0;
            let p = m.run_step(Input::Confirm);
            assert!(p.contains(&Request::OpenRace), "FUN_10021a70 ends with +0x1c = 3");
            let j = &m.game;
            assert_eq!((j.track_number, j.day_hour, j.weather), (5, 43200, 2));
            assert_eq!((j.fields.e44, j.fields.e54, j.fields.e58), (7, 0, 1));
            assert_eq!(&j.grid.cars[..4], &[2, 5, 7, 9]);
            assert_eq!(&j.grid.start_order[..4], &[7, 9, 2, 5]);
            assert_eq!((j.grid.car_number, j.player_car), (4, 9));
            assert_eq!(j.players, u32::from(region));
            assert_eq!(j.session_kind, kind);
            assert_eq!(j.state, Door::Race);
            assert_eq!(j.rain_20e60, 0);
            assert_eq!((j.fields.c44, j.frontend_exit_sky), (0xc, Some(0xc)));
        }
    }

    #[test]
    fn screen_16_has_left_right_select_in_duration_line() {
        let mut m = Menus::default();
        m.go_to(LE_MANS_TRACK);
        for (line, dir) in [
            (2, "Left/Right - Select"),
            (3, "Enter - Select"),
            (0, "Enter - Select"),
        ] {
            m.mut_block().selected = line;
            let r = m.footer();
            assert_eq!(r.right, Some(dir), "line {line}");
            assert_eq!(r.left, Some("Up/Down - Move Menu"));
        }
    }

    #[test]
    fn qualify_16_zeros_tc_and_ba_coming_from_27() {
        let mut m = Menus::default();
        m.go_to(LE_MANS_TRACK);
        m.game.adjustments.traction_control = true;
        m.game.adjustments.brake_assist = true;
        m.mut_block().selected = 3;
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (CAR_SETUP_ADJUSTMENT, LE_MANS_TRACK));
        assert_eq!(m.game.session_kind, 5, "Car Setup writes type 5");
        m.run_step(Input::Return);
        assert_eq!(m.screen, LE_MANS_TRACK);
        m.game.adjustments.traction_control = true;
        m.game.adjustments.brake_assist = true;
        m.mut_block().selected = 0;
        m.run_step(Input::Right);
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace), "FUN_10024430 opens the session (+0x1c = 3)");
        assert!(!m.game.adjustments.traction_control && !m.game.adjustments.brake_assist);
        assert_eq!((m.game.session_kind, m.game.qualifying_laps), (11, 3));
        assert_eq!(m.game.fields.e44, DURATIONS_LE_MANS[m.duration_le_mans]);
        assert_eq!(m.game.state, Door::Race);
        assert_eq!(
            (m.game.fields.c44, m.game.rain_20e60),
            (0, condition_rain(m.game.time_101ef40c_condition))
        );
    }

    #[test]
    fn factor_fun_10023f80_per_duration_is_mode() {
        assert_eq!(duration_factors(0x5460, 0), Some([0.72; 3]));
        assert_eq!(duration_factors(0xa8c0, 0), Some([0.75; 3]));
        assert_eq!(duration_factors(0x278d00, 1), Some([0.9; 3]));
        let f = duration_factors(0x1a5e0, 1).unwrap();
        assert!(
            (f[0] - 0.86).abs() < 1e-5 && (f[1] - 0.85).abs() < 1e-5 && (f[2] - 0.82).abs() < 1e-5
        );
        assert_eq!(duration_factors(123, 0), None);
    }

    #[test]
    fn qualify_16_writes_fun_10024430_tail_and_opens_session() {
        let mut m = Menus::default();
        m.go_to(LE_MANS_TRACK);
        m.duration_le_mans = 1; // 24 min
        m.mut_block().selected = 0;
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
        let j = &m.game;
        assert_eq!(
            (j.session_kind, j.track_number, j.day_hour, j.weather),
            (11, 7, 0xc4e0, 0)
        );
        assert_eq!(
            (j.fields.e44, j.fields.e54, j.players),
            (0xa8c0, 0x278d00 / 0xa8c0, 1)
        );
        assert_eq!(j.factors, [0.75, 1.0, 0.75, 0.75]);
        assert_eq!(j.state, Door::Race);
    }

    #[test]
    fn the_24_hours_use_screen_28_mode() {
        let mut m = Menus::default();
        let mut p = Vec::new();
        m.go_to(SELECT_MODE);
        m.previous = MAIN_MENU;
        m.execute(Action::ModeLeMans(1), &mut p);
        assert_eq!((m.screen, m.game.mode_le_mans_1024de40), (EMAIL_LIST, 1));
        m.game.mode_le_mans = 0;
        m.go_to(LE_MANS_TRACK);
        m.execute(Action::OpenRaceLeMans, &mut p);
        assert_eq!((m.game.session_kind, m.game.mode_le_mans), (5, 1));
        let mut m = Menus::default();
        m.go_to(SELECT_MODE);
        m.previous = CHAMPIONSHIP;
        m.execute(Action::ModeLeMans(1), &mut p);
        assert_eq!((m.screen, m.game.mode_le_mans, m.game.mode_le_mans_1024de40), (EMAIL_LIST, 1, 0));
    }

    #[test]
    fn the_24_hours_mount_grid_24() {
        let new = || {
            let mut m = Menus::default();
            m.teams_that_exist = (1..=90).collect();
            m.campaign.careers[usize::from(REGION_LE_MANS)].player_team = 5;
            m.go_to(LE_MANS_TRACK);
            m
        };
        let mut m = new();
        m.mut_block().selected = 0;
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
        let g = &m.game.grid;
        assert_eq!((g.car_number, m.game.player_car), (24, 5));
        assert_eq!(g.start_order[21], 5);
        assert!(g.cars[..24].windows(2).all(|w| w[0] < w[1]), "unique and increasing ids");
        let mut order = g.start_order[..24].to_vec();
        order.sort_unstable();
        assert_eq!(&order[..], &g.cars[..24]);
        let mut m = new();
        let mut p = Vec::new();
        m.execute(Action::OpenRaceLeMans, &mut p);
        let g = &m.game.grid;
        assert_eq!((m.game.session_kind, g.car_number, g.start_order[0]), (5, 24, 5));
        let keys: Vec<u8> =
            g.start_order[1..24].iter().map(|&i| crate::attract_24h::grid_key(i)).collect();
        assert!(keys.windows(2).all(|w| w[0] >= w[1]));
        let mut m = new();
        m.campaign.careers[usize::from(REGION_LE_MANS)].player_team = 0;
        m.execute(Action::OpenRaceLeMans, &mut p);
        assert_eq!(m.game.grid.car_number, 0);
    }

    #[test]
    fn the_9_10_sky_follows_track_weather_and_day_time() {
        let c = |track, weather, e60, t, r: i32| n9_10_sky_index(track, weather, e60, t, || r);
        assert_eq!(c(6, 0, 0, 0, 1), Some(0x14));
        assert_eq!((c(16, 1, 0, 0, 0), c(16, 1, 3, 0, 0)), (Some(0x1f), Some(0x1e)));
        assert_eq!((c(6, 2, 0, 0, 0), c(6, 3, 0, 0, 0)), (Some(0x21), Some(0x20)));
        assert_eq!(c(8, 0, 0, 3, 3), Some(4));
        assert_eq!((c(8, 1, 0, 3, 2), c(8, 1, 3, 3, 1)), (Some(0x12), Some(0xf)));
        assert_eq!((c(2, 2, 0, 0, 0), c(2, 3, 0, 0, 1)), (Some(0xc), Some(0x1c)));
        assert_eq!(c(2, 0, 0, 1, 1), Some(0x14));
        assert_eq!((c(2, 0, 0, 2, 2), c(2, 1, 0, 2, 0), c(2, 3, 0, 2, 0)), (Some(7), Some(0x15), Some(0x1b)));
        assert_eq!((c(2, 0, 0, 3, 0), c(2, 1, 0, 3, 2)), (Some(8), Some(0x1a)));
        assert_eq!(c(2, 7, 0, 0, 0), None);
    }

    #[test]
    fn championship_race_carries_sky_and_round_rain() {
        for (region, kind) in [(0u8, 3u32), (1, 4)] {
            let mut m = Menus::default();
            m.campaign.region = region;
            m.campaign.seasons[region as usize].rounds[0] = Round {
                track: 2,
                weather: 0,
                day_time: 2,
                e60: 3,
                e18: 0.25f32.to_bits(),
                e44: 5,
                ..Round::default()
            };
            m.campaign.standings =
                [5u8, 2, 13, 9].iter().map(|&t| Standing { team_id: t, points: 0 }).collect();
            m.campaign.player_team = 9;
            m.campaign.mode_eb30 = 1;
            let mut mirror = m.game.attract_prng;
            let mut p = Vec::new();
            m.execute(Action::OpenChampionshipRace, &mut p);
            assert!(p.contains(&Request::OpenRace));
            let g = &m.game.grid;
            assert_eq!((g.car_number, m.game.player_car), (4, 9));
            assert_eq!(&g.start_order[..4], &[9, 2, 5, 13]);
            assert_eq!(&g.cars[..4], &[2, 5, 9, 13]);
            let expected = FRONTEND_EXIT_SKY[(mirror.rand() as i32).rem_euclid(3) as usize + 0x13];
            let j = &m.game;
            assert_eq!((j.session_kind, j.rain_20e60), (kind, 3));
            assert_eq!((j.fields.c44, j.frontend_exit_sky), (expected, Some(expected)));
            assert_eq!(j.mode_le_mans, 1);
            let f = f32::from_bits;
            let factors = if region == 0 {
                [f(0x3f33_3333), 0.25, f(0x3f4c_cccd), f(0x3f38_51ec)]
            } else {
                [f(0x3f4c_cccd), 0.25, f(0x3f66_6666), f(0x3f4c_cccd)]
            };
            assert_eq!(j.factors, factors);
            assert_eq!(j.fields.e44, 5, "the laps of the round");
            m.easy = true;
            m.frontend_exit_easy();
            let j = &m.game;
            assert_eq!(j.factors, [factors[0] * 0.5, 0.25, factors[2] * 0.5, factors[3] * 0.5]);
            assert_eq!(j.fields.e44, 1);
        }
        let mut m = Menus::default();
        m.campaign.seasons[0].rounds[0] = Round { track: 2, weather: 2, ..Round::default() };
        m.execute(Action::OpenChampionshipRace, &mut Vec::new());
        assert_eq!((m.game.fields.c44, m.game.frontend_exit_sky), (0xc, Some(0xc)));
    }

    #[test]
    fn championship_factors_by_region_is_by_eb30() {
        let f = f32::from_bits;
        let (a, b, c, d) = (f(0x3f33_3333), f(0x3f38_51ec), f(0x3f4c_cccd), f(0x3f66_6666));
        assert_eq!(championship_factors(0, 4, 1.5, 1), [a, 1.5, c, b]);
        assert_eq!(championship_factors(1, 4, 1.5, 0), [a, 1.5, c, a]);
        assert_eq!(championship_factors(1, 4, 1.5, 1), [c, 1.5, d, c]);
        let mut m = Menus::default();
        m.campaign.region = 1;
        m.campaign.mode_eb30 = 0;
        m.campaign.seasons[1].rounds[0].e18 = 2.0f32.to_bits();
        m.go_to(NEXT_RACE);
        m.mut_block().selected = 0;
        m.run_step(Input::Confirm);
        assert_eq!(m.game.session_kind, 10);
        assert_eq!((m.game.factors, m.game.mode_le_mans), ([a, 2.0, c, a], 0));
    }

    #[test]
    fn round_e18_comes_from_lmcd_end() {
        let Some(e) = install_calendar() else {
            return;
        };
        let e18 = |k: usize| -> Vec<f32> { e[k].rounds.iter().map(|r| f32::from_bits(r.e18)).collect() };
        assert_eq!(e18(0), [3.0; 10]);
        assert_eq!(e18(1), [1.0; 10]);
    }

    #[test]
    fn new_season_draws_by_original_order() {
        let mut m = Menus::default();
        for r in m.campaign.seasons[0].rounds.iter_mut() {
            (r.p11, r.p12, r.p13) = (40, 30, 20);
        }
        let mut mirror = m.game.attract_prng;
        let mut hundred = || (mirror.rand() % 100) as u8;
        let weathers: Vec<u8> = (0..20)
            .map(|i| if i < 10 { round_weather(hundred(), 40, 30, 20) } else { round_weather(hundred(), 0, 0, 0) })
            .collect();
        let times: Vec<u8> = (0..20).map(|i| round_day_time(hundred(), i >= 10)).collect();
        let cards: Vec<u8> = (0..2).map(|_| (mirror.rand() % 7) as u8).collect();
        m.campaign.new_season(0, &mut m.game.attract_prng);
        let c = &m.campaign;
        let all = |f: fn(&Round) -> u8| -> Vec<u8> {
            c.seasons.iter().flat_map(|e| e.rounds.iter().map(f)).collect()
        };
        assert_eq!(all(|r| r.weather), weathers);
        assert_eq!(all(|r| r.day_time), times);
        assert!(weathers[10..].iter().all(|&v| v == 3));
        let models: Vec<u8> = c.emails.iter().map(|e| e.model.unwrap()).collect();
        assert_eq!(models, cards);
        assert_eq!(m.game.attract_prng, mirror);
    }

    #[test]
    fn classes_2_3_4_is_career_email_9() {
        use crate::attract_24h::CrtRand;
        let mut c = Championship::default();
        let mut rand = CrtRand::with_seed(5);
        c.put_career_email(0, 0x10, &mut rand);
        c.put_career_email(0, 0x31, &mut rand);
        c.put_career_email(2, 0x10, &mut rand);
        c.put_career_email(3, 0x10, &mut rand);
        c.put_career_email(9, 0x31, &mut rand);
        let mut expected = rand;
        c.put_career_email(4, 0x10, &mut rand);
        let v: Vec<(u8, u8, &str)> =
            c.emails.iter().map(|e| (e.class, e.team, e.subject.as_str())).collect();
        assert_eq!(
            v,
            [
                (0, 0x31, "GT2 Offer"),
                (2, 0x10, "GT1 Warning!"),
                (3, 0x10, "GT1 Bye Bye!"),
                (9, 0x31, "GT2 Bye Bye!"),
                (4, 0x10, "GT1 Withdrawal"),
            ]
        );
        let m: Vec<u8> = c.emails.iter().map(|e| e.model.unwrap()).collect();
        assert!((44..=57).contains(&m[1]) && (66..=79).contains(&m[2]));
        assert!(CLASS_9_CARDS.contains(&m[3]));
        assert_eq!(m[4], 58 + (expected.rand() & 7) as u8);
        c.language = 3;
        c.put_career_email(2, 0x50, &mut rand);
        assert_eq!(c.emails.last().unwrap().subject, format!("{} ¡Atención!", PROTOTYPE_LABEL[3]));
    }

    #[test]
    fn return_to_frontend_seeds_with_clock_and_stays_with_0x10() {
        let mut j = Game::default();
        j.seed_frontend_init(1000);
        let s = j.seed_0x10;
        j.seed_return_to_frontend(2000);
        let mut r = crate::attract_24h::CrtRand::with_seed(2000);
        assert_eq!(j.loading_screen, if r.rand() & 1 == 0 { 3 } else { 1 });
        assert_eq!(j.attract_prng, r);
        assert_eq!(j.seed_0x10, s);
    }

    #[test]
    fn enter_in_24_h_without_team_puts_two_and_extra_offers() {
        use crate::attract_24h::CrtRand;
        let mut c = Championship::default();
        c.extra_offers = [true, false, true];
        let mut rand = CrtRand::with_seed(7);
        let mut expected = rand;
        c.open_le_mans(&mut rand);
        let v: Vec<(u8, u8)> = c.emails.iter().map(|m| (m.class, m.team)).collect();
        assert_eq!(v, [(7, 0x31), (7, 0x2d), (14, 0x51), (10, 0x14)]);
        for _ in 0..4 {
            expected.rand();
        }
        assert_eq!(rand, expected, "one rand() per e-mail");
        assert_eq!(c.stage, 0x19);
    }

    #[test]
    fn put_email_spends_one_crt_rand_per_email_rank() {
        use crate::attract_24h::CrtRand;
        let mut c = Championship {
            region: REGION_LE_MANS,
            ..Championship::default()
        };
        let mut rand = CrtRand::with_seed(1234);
        let mut expected = rand;
        c.put_email(CLASS_OFFER_LE_MANS, 0x10, &mut rand);
        assert_eq!(c.emails[0].model, Some(21 + (expected.rand() % 16) as u8));
        assert_eq!(rand, expected);
        c.put_email(CLASS_OFFER_LE_MANS, 0x10, &mut rand);
        assert_eq!(rand, expected);
        c.put_email(CLASS_BEM_COMING_LE_MANS, 0x10, &mut rand);
        assert_eq!(c.emails[0].model, Some(37 + (expected.rand() % 7) as u8));
        assert_eq!(rand, expected);
        c.region = 0;
        c.put_career_email(8, 0x10, &mut rand);
        let k = CLASS_8_CARDS[(expected.rand() % 2) as usize];
        assert_eq!(c.emails.last().unwrap().model, Some(k));
        assert_eq!(rand, expected);
    }

    #[test]
    fn new_season_extra_offers() {
        let mut m = Menus::default();
        m.campaign.extra_offers = [true, false, true];
        let mut mirror = m.game.attract_prng;
        for _ in 0..(20 + 20 + 2 + 2) {
            mirror.rand();
        }
        m.campaign.new_season(0, &mut m.game.attract_prng);
        assert_eq!(m.game.attract_prng, mirror);
        let extra: Vec<(u8, u8, Option<u8>, &str)> = m.campaign.careers[0].emails[2..]
            .iter()
            .map(|e| (e.class, e.team, e.model, e.subject.as_str()))
            .collect();
        assert_eq!(
            extra,
            [(15, 0x51, Some(101), "Prototype Cheat Car"), (11, 0x14, Some(105), "GT1 Cheat Car")]
        );
        assert_eq!(cheat_car_subject_in(0x50, 1), "Prototype Voiture Cachée");
        assert_eq!(cheat_car_subject_in(0x31, 5), "GT2 Enganar Carro");

        let mut m = Menus::default();
        m.campaign.extra_offers = [true; 3];
        m.campaign.profile_start(&mut m.game.attract_prng);
        for k in 0..2 {
            let classes: Vec<u8> = m.campaign.careers[k].emails.iter().map(|e| e.class).collect();
            assert_eq!(classes, [6, 6, 15, 13, 11]);
        }
        assert_eq!(m.campaign.extra_offers, [false; 3]);
    }

    #[test]
    fn frontend_init_seeds_with_clock() {
        let mut j = Game::default();
        j.seed_frontend_init(1_700_000_000);
        let mut r = crate::attract_24h::CrtRand::with_seed(1_700_000_000);
        assert_eq!(j.seed_0x10, r.rand() % 1000);
        assert_eq!(j.loading_screen, if r.rand() % 2 == 0 { 3 } else { 1 });
        assert_eq!(j.attract_prng, r);
        let e = 1_700_000_000u32.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
        assert_eq!(j.seed_0x10, ((e >> 16) & 0x7fff) % 1000);
    }

    #[test]
    fn new_season_zeros_only_that_original_zeros() {
        let mut m = Menus::default();
        {
            let k = m.campaign.mut_career();
            k.round = 4;
            k.player_team = 0x31;
            k.view_team = 0x2d;
            k.selected = 2;
            k.first_visible = 1;
            k.promised_team = Some(0x40);
            k.mode_eb30 = 1;
            k.standings = [(0x31, 10), (0x2d, 6)]
                .map(|(team_id, points)| Standing { team_id, points })
                .to_vec();
        }
        m.campaign.new_season(0, &mut m.game.attract_prng);
        let k = m.campaign.career();
        assert_eq!((k.round, k.player_team, k.selected, k.first_visible), (0, 0, 0, 0));
        assert_eq!(k.promised_team, None);
        assert_eq!((k.view_team, k.mode_eb30), (0x2d, 1));
        let c: Vec<(u8, u32)> = k.standings.iter().map(|s| (s.team_id, s.points)).collect();
        assert_eq!(c, [(0x31, 0), (0x2d, 0)]);
        assert_eq!(k.emails.len(), 2, "only the two offers of the new season");
    }

    #[test]
    fn profile_start_runs_new_season_in_two_careers() {
        let mut m = Menus::default();
        for r in m.campaign.seasons[1].rounds.iter_mut() {
            (r.p11, r.p12, r.p13) = (10, 50, 20);
        }
        let mut mirror = m.game.attract_prng;
        let mut one_season = || {
            let mut hundred = || (mirror.rand() % 100) as u8;
            let weathers: Vec<u8> = (0..20)
                .map(|i| if i < 10 { round_weather(hundred(), 0, 0, 0) } else { round_weather(hundred(), 10, 50, 20) })
                .collect();
            let times: Vec<u8> = (0..20).map(|i| round_day_time(hundred(), i >= 10)).collect();
            let cards: Vec<u8> = (0..2).map(|_| (mirror.rand() % 7) as u8).collect();
            (weathers, times, cards)
        };
        let first = one_season();
        let second = one_season();
        m.campaign.profile_start(&mut m.game.attract_prng);
        let c = &m.campaign;
        let all = |f: fn(&Round) -> u8| -> Vec<u8> {
            c.seasons.iter().flat_map(|e| e.rounds.iter().map(f)).collect()
        };
        assert_eq!(all(|r| r.weather), second.0);
        assert_eq!(all(|r| r.day_time), second.1);
        let cards = |k: usize| -> Vec<u8> {
            c.careers[k].emails.iter().map(|e| e.model.unwrap()).collect()
        };
        assert_eq!(cards(0), first.2);
        assert_eq!(cards(1), second.2);
        assert!(c.careers[2].emails.is_empty());
        assert_eq!(c.region, 0);
        assert_eq!(m.game.attract_prng, mirror);
    }

    #[test]
    fn round_e60_comes_from_lmcd_end() {
        let Some(e) = install_calendar() else {
            return;
        };
        let sprint: Vec<u32> = e[0].rounds.iter().map(|r| r.e60).collect();
        let endurance: Vec<u32> = e[1].rounds.iter().map(|r| r.e60).collect();
        assert_eq!(sprint, [0, 3, 3, 3, 3, 3, 3, 3, 3, 3]);
        assert_eq!(endurance, [3; 10]);
    }

    #[test]
    fn tires_of_24h_signing_follow_the_drawn_condition() {
        let tires = |rain, lightning, density| {
            let mut j = Game::default();
            j.june_ws_weather = JuneWsWeather {
                rain,
                fog: 0,
                lightning,
                fog_distance: 1.0,
                rain_density: density,
            };
            j.tires_of_24h_signing();
            j.adjustments.tires
        };
        // `FUN_10055ee0`: lightning 3, no rain 1, rain != 0x4b0 3, rain 0x4b0 2.
        assert_eq!(tires(1, 1, 0x4b0), Tires::Rain);
        assert_eq!(tires(0, 0, 0x4b0), Tires::Soft);
        assert_eq!(tires(1, 0, 600), Tires::Rain);
        assert_eq!(tires(1, 0, 0x4b0), Tires::Intermediate);
    }

    #[test]
    fn june_ws_condition_and_24_hours_rain() {
        let weights = [50, 20, 0, 0, 5, 0, 0, 20, 0, 5, 0];
        assert_eq!(june_ws_condition(&weights, 0), Some(0));
        assert_eq!(june_ws_condition(&weights, 49), Some(0));
        assert_eq!(june_ws_condition(&weights, 50), Some(1));
        assert_eq!(june_ws_condition(&weights, 70), Some(4));
        assert_eq!(june_ws_condition(&weights, 75), Some(7));
        assert_eq!(june_ws_condition(&weights, 99), Some(9));
        assert_eq!(june_ws_condition(&weights, 100), None);
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 6, 7, 10].map(condition_rain),
            [3, 2, 1, 1, 0, 0, 0, 3, 3]
        );
        // Made-up conditions with those weights (R F L FogDist R G B RainDensity Start), one per
        // icon branch.
        let rows = [
            (0, 0, 0, 4.0, 1000), (1, 1, 0, 4.0, 1200), (1, 1, 0, 2.0, 600), (1, 0, 0, 1.0, 500),
            (1, 1, 1, 0.3, 200), (0, 0, 1, 1.0, 1000), (1, 0, 1, 0.1, 100), (0, 1, 0, 2.0, 1000),
            (0, 1, 0, 0.6, 1000), (0, 1, 0, 0.5, 1000), (0, 1, 0, 0.1, 1000),
        ];
        let text: String = std::iter::once(format!("WCONDNUM {}\n", rows.len()))
            .chain(rows.iter().zip(weights).map(|(&(r, f, l, d, n), w)| {
                format!("WCOND {r} {f} {l} {d} 100 100 100 {n} {w}\n")
            }))
            .collect();
        let ws = lm24_data::ws::WeatherScript::parse(&text);
        assert_eq!(ws.conditions.len(), rows.len());
        let mut j = Game::default();
        let mut mirror = j.attract_prng;
        j.draw_time_condition(&ws.conditions);
        let r = (mirror.rand() % 100) as i32;
        assert_eq!(Some(j.time_101ef40c_condition as usize), june_ws_condition(&weights, r));
        // The screen 16 icon is the drawn condition's.
        let k = j.time_101ef40c_condition as usize;
        assert_eq!(j.june_ws_weather, JuneWsWeather::of(&ws.conditions[k]), "condition {k}");
        let icons: Vec<&str> =
            ws.conditions.iter().map(|c| icon_16(&JuneWsWeather::of(c))).collect();
        assert_eq!(
            icons,
            [
                "sun.f24", "sp1.f24", "rain.f24", "rain.f24", "storm.f24", "storm.f24",
                "storm.f24", "sun.f24", "sun.f24", "fog.f24", "fog.f24"
            ]
        );
        j.time_101ef40c_condition = 4;
        j.fields.c44 = 7;
        j.open_race(RaceOrigin::LeMans { ticks: 0x5460 });
        assert_eq!((j.session_kind, j.fields.c44, j.fields.e58), (5, 0, 4));
        assert_eq!(j.rain_20e60, 0);
        let mut j = Game::default();
        j.open_race(RaceOrigin::SelectTrack);
        assert_eq!(j.rain_20e60, 3);
    }

    #[test]
    fn branch_attract_applies_fun_100180c0() {
        let mut j = Game {
            atrativo: true,
            player_car: 5,
            attract_rand: 1,
            ..Game::default()
        };
        j.open_race(RaceOrigin::LeMans { ticks: 0x5460 });
        assert_eq!(j.state, Door::Race);
        assert_eq!(j.session_kind, 4);
        assert_eq!(j.grid.car_number, 13);
        assert_eq!(j.fields.e44, 3);
        assert_eq!(j.fields.c44, 10);
        assert_eq!(j.track_number, 1);
        assert!(!j.grid.start_order[..12].contains(&5));
        assert_eq!(j.factors, [0.7, 0.5, 0.8, 0.7]);
    }

    #[test]
    fn the_24h_race_writes_measured_fields() {
        let mut m = Menus::default();
        m.go_to(LE_MANS_TRACK);
        m.duration_le_mans = 4;
        m.mut_block().selected = 1;
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
        let j = &m.game;
        assert_eq!(
            (j.session_kind, j.track_number, j.day_hour, j.weather),
            (5, 7, 0xc4e0, 0)
        );
        assert_eq!(
            (j.fields.e44, j.fields.e54, j.fields.c78, j.fields.c44),
            (0x278d00, 1, 0, 0)
        );
        assert_eq!(j.players, 1);
        assert_eq!(j.factors, [0.9, 1.0, 0.9, 0.9]);
        assert_eq!(j.state, Door::Race);
    }

    #[test]
    fn screen_40_has_qualify_race_car_setup_and_back() {
        let mut m = Menus::default();
        m.go_to(CHAMPIONSHIP_SEASON);
        m.go_to(NEXT_RACE);
        let texts: Vec<String> = m.items().iter().map(|i| m.item_text(i)).collect();
        assert_eq!(texts, ["Qualify (1 Lap)", "Race", "Car Setup", "Back"]);
        assert_eq!(m.block().selected, 2, "starts at Car Setup");
        assert_eq!(m.block().visible, 5);
        m.run_step(Input::Top);
        m.run_step(Input::Top);
        assert!(m.run_step(Input::Left).is_empty(), "already at 1 lap");
        assert_eq!(m.run_step(Input::Right), vec![Request::Sound(VALUE_SOUND)]);
        assert_eq!(m.item_text(&m.items()[0]), "Qualify (3 Laps)");
        assert!(m.run_step(Input::Right).is_empty(), "stops at 3 laps");
        go_and_confirms(&mut m, 2);
        assert_eq!((m.screen, m.previous), (CAR_SETUP_ADJUSTMENT, NEXT_RACE));
        let mut m = Menus::default();
        m.go_to(CHAMPIONSHIP_SEASON);
        m.go_to(NEXT_RACE);
        m.run_step(Input::Return);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        m.go_to(CAR_SETUP_ADJUSTMENT);
        m.go_to(NEXT_RACE);
        m.run_step(Input::Return);
        assert_eq!(m.screen, CHAMPIONSHIP);
    }

    #[test]
    fn screen_42_new_endurance_goes_to_28_and_new_sprint_to_12() {
        for (i, destination) in [(0, SELECT_MODE), (1, EMAIL_LIST), (2, MAIN_MENU)] {
            let mut m = Menus::default();
            m.go_to(CHAMPIONSHIP);
            m.mut_block().selected = i;
            m.run_step(Input::Confirm);
            assert_eq!(m.screen, destination, "item {i}");
            if destination != MAIN_MENU {
                assert_eq!(m.previous, CHAMPIONSHIP, "DAT_101e29a0 = 0x2a");
            }
        }
    }

    #[test]
    fn continue_puts_career_class_that_active() {
        let mut m = Menus::default();
        m.campaign.careers[0].player_team = 49; // GT2 → 0
        m.campaign.careers[1].player_team = 70; // → 1
        m.execute(Action::ContinueSeason(1), &mut Vec::new());
        assert_eq!(m.campaign.stage, 1);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        m.go_to(CHAMPIONSHIP);
        m.execute(Action::ContinueSeason(0), &mut Vec::new());
        assert_eq!(m.campaign.stage, 0);
        m.campaign.careers[0].player_team = 5; // → 2
        m.execute(Action::ContinueSeason(0), &mut Vec::new());
        assert_eq!(m.campaign.stage, 2);
        m.campaign.careers[1].player_team = 0;
        m.execute(Action::NewSeason(1), &mut Vec::new());
        assert_eq!(m.campaign.stage, 2);
    }

    #[test]
    fn screen_42_empty_career_does_not_begin_season() {
        let mut m = Menus::default();
        m.campaign.careers[1].round = 3;
        m.campaign.careers[1].emails.clear();
        m.execute(Action::NewSeason(1), &mut Vec::new());
        assert_eq!(m.campaign.region, 1);
        assert_eq!(m.campaign.careers[1].round, 3, "without FUN_100201c0");
        assert!(m.campaign.careers[1].emails.is_empty());
        let mut m = Menus::default();
        m.campaign.careers[0].player_team = 49;
        m.campaign.careers[0].round = 3;
        m.execute(Action::NewSeason(0), &mut Vec::new());
        assert_eq!(m.campaign.region, 0);
        assert_eq!(m.campaign.careers[0].round, 0, "FUN_100201c0 clears it");
        assert_eq!(m.campaign.careers[0].player_team, 0);
    }

    /// `FUN_1004c660` cases 0/1: with an empty career, the set flags `e1c4/c8/cc` put the
    /// *Cheat Car* offers (`FUN_10020640`) in the inbox that becomes active, without repeats.
    #[test]
    fn screen_42_empty_career_adds_the_set_extra_offers() {
        let mut m = Menus::default();
        m.campaign.careers[1].emails.clear();
        m.campaign.extra_offers = [true, false, true];
        m.execute(Action::NewSeason(1), &mut Vec::new());
        let inbox: Vec<(u8, u8)> =
            m.campaign.careers[1].emails.iter().map(|e| (e.class, e.team)).collect();
        assert_eq!(inbox, [(15, 0x51), (11, 0x14)]);
        assert!(m.campaign.careers[0].emails.iter().all(|e| e.class < 10), "only the active one");
        m.go_to(CHAMPIONSHIP);
        m.execute(Action::NewSeason(1), &mut Vec::new());
        assert_eq!(m.campaign.careers[1].emails.len(), 2, "no repeats");
    }

    #[test]
    fn sign_draws_class_grid_with_player_in_end() {
        let mut c = Championship::default();
        c.player_team = 49;
        let exist: Vec<u8> = (1..=90).collect();
        c.draw_grid(&exist, &mut crate::attract_24h::CrtRand::default());
        assert_eq!(c.stage, 0, "49 < 61 → class 0");
        assert_eq!(c.standings.len(), 16);
        assert_eq!(c.standings.last().unwrap().team_id, 49);
        let mut ids: Vec<u8> = c.standings.iter().map(|s| s.team_id).collect();
        assert!(ids.iter().all(|&e| (31..=60).contains(&e) && e != 44));
        assert!(c.standings.iter().all(|s| s.points == 0));
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 16, "no repeats");
        assert_eq!(Championship::team_class(70), 1);
        assert_eq!(Championship::team_class(5), 2);
        c.player_team = 70;
        c.draw_grid(&exist, &mut crate::attract_24h::CrtRand::default());
        assert_eq!(c.standings.len(), 13);
        c.draw_grid(&[], &mut crate::attract_24h::CrtRand::default());
        assert_eq!(
            c.standings,
            vec![Standing {
                team_id: 70,
                points: 0
            }]
        );
        c.player_team = 49;
        let mut r = crate::attract_24h::CrtRand::with_seed(99);
        let mut expected = r;
        c.draw_grid(&exist, &mut r);
        let first = loop {
            let t = (expected.rand() % 30) as u8 + 31;
            if t != 44 && t != 49 {
                break t;
            }
        };
        assert_eq!(c.standings[0].team_id, first);
    }

    #[test]
    fn race_gap_points_per_place_and_player_sum_note() {
        let mut c = Championship::default();
        c.stage = 1; // N = 13
        c.player_team = 70;
        c.standings = (61..74u8)
            .map(|t| Standing {
                team_id: t,
                points: 1,
            })
            .collect();
        c.round = 3;
        let mut arrival: Vec<u32> = vec![72, 61, 70];
        arrival.extend((62..74u32).filter(|t| ![70, 72].contains(t)));
        assert_eq!(arrival.len(), 13);
        c.score_race(&arrival);
        let points = |t: u8| c.standings.iter().find(|s| s.team_id == t).unwrap().points;
        assert_eq!(points(72), 11);
        assert_eq!(points(61), 7);
        assert_eq!(points(70), 5);
        assert_eq!(points(62), 4, "4th place = 3");
        assert_eq!(points(73), 1, "13.º = 0");
        assert_eq!(c.round_points[11][3], 10);
        assert_eq!(c.round_points[0][3], 6);
        assert_eq!(c.round_points[9][3], 4);
        // 100 − 2 × 100 / 12 = 100 − 16.
        assert_eq!(c.note_sum, 84);
        assert_eq!(c.round, 3, "the round only goes up at the end of FUN_10022e20");
        c.score_race(&[0]);
        assert_eq!(c.round_points[0][3], 0);
        assert_eq!(c.note_sum, 84);
    }

    #[test]
    fn offers_remove_if_with_mean_lowers_and_index_moves_how_in_original() {
        let with = |emails: &[(u8, u8)], round: u8, sum: i32| {
            let mut c = Championship::default();
            c.player_team = 1;
            c.round = round;
            c.note_sum = sum;
            for &(class, team) in emails {
                c.emails.push(Email {
                    class,
                    team,
                    read: false,
                    subject: String::new(),
                    body: Vec::new(),
                    model: None,
                });
            }
            c
        };
        let classes = |c: &Championship| c.emails.iter().map(|e| (e.class, e.team)).collect::<Vec<_>>();
        let mut r = crate::attract_24h::CrtRand::default();
        let mut c = with(&[(0, 16)], 6, 350);
        c.remove_offers(&mut r);
        assert_eq!(classes(&c), vec![(4, 16)]);
        let mut c = with(&[(0, 16)], 5, 300);
        c.remove_offers(&mut r);
        assert_eq!(classes(&c), vec![(0, 16)], "not yet at round 6");
        let mut c = with(&[(2, 3)], 6, 350);
        c.remove_offers(&mut r);
        assert_eq!(classes(&c), vec![(2, 3)]);
        let mut c = with(&[(0, 16), (2, 3)], 6, 350);
        c.remove_offers(&mut r);
        assert_eq!(classes(&c), vec![(2, 3), (4, 16), (4, 3)]);
        assert_eq!(team_tier(0x14), 255);
        assert_eq!(OFFER_TRIPLOS[43][0], [43, 7, 6]);
        assert_eq!(REMOVED_ROUND[43][..4], [8, 5, 8, 8]);
    }

    #[test]
    fn offers_comes_from_player_tier_and_round_goes_up_in_end() {
        let base = |sum: i32| {
            let mut c = Championship::default();
            c.player_team = 1;
            c.round = 6;
            c.note_sum = sum;
            c
        };
        let classes = |c: &Championship| c.emails.iter().map(|e| (e.class, e.team)).collect::<Vec<_>>();
        let mut r = crate::attract_24h::CrtRand::default();
        let mut c = base(420);
        c.offer_offers(&mut r);
        assert_eq!(classes(&c), vec![(0, 1), (0, 10)]);
        let mut c = base(665);
        c.offer_offers(&mut r);
        assert_eq!(classes(&c), vec![(0, 1), (0, 10), (0, 13)]);
        let mut c = base(665);
        c.promised_team = Some(2);
        c.offer_offers(&mut r);
        assert!(c.emails.is_empty());
        let mut c = base(665);
        c.put_career_email(4, 1, &mut r);
        c.offer_offers(&mut r);
        assert_eq!(classes(&c), vec![(4, 1)]);
        let mut c = base(665);
        for t in [2, 3, 4, 5, 8] {
            c.put_career_email(4, t, &mut r);
        }
        c.offer_offers(&mut r);
        assert_eq!(c.emails.len(), 5);
        let mut c = base(420);
        c.stage = 0;
        assert!(!c.championship_result(&[], &mut r));
        assert_eq!(c.round, 7);
    }

    #[test]
    fn championship_return_goes_to_15_to_30_or_to_12() {
        let with = |kind: u32, round: u8, sum: i32| {
            let mut m = Menus::default();
            m.game.session_kind = kind;
            m.campaign.player_team = 1;
            m.campaign.round = round;
            m.campaign.note_sum = sum;
            m
        };
        let mut m = with(3, 2, 300);
        m.after_championship_race(&[]);
        assert_eq!((m.screen, m.campaign.round), (STANDINGS, 3));
        let mut m = with(4, 9, 1000);
        m.after_championship_race(&[]);
        assert_eq!((m.screen, m.campaign.round), (SEASON_RESULTS, 10));
        let mut m = with(3, 7, 0);
        m.after_championship_race(&[]);
        assert_eq!((m.screen, m.campaign.player_team), (EMAIL, 0));
        let mut m = with(1, 2, 300);
        let before = m.screen;
        assert!(m.after_championship_race(&[]).is_empty());
        assert_eq!((m.screen, m.campaign.round), (before, 2));
    }

    #[test]
    fn the_24_h_give_place_in_class_and_victory() {
        let with = |player: u32, order: &[u32]| {
            let mut m = Menus::default();
            m.game.session_kind = 5;
            m.game.player_car = player;
            m.game.grid.car_number = order.len() as u32;
            m.game.grid.start_order = [0; GRID_PLACES];
            m.game.grid.start_order[..order.len()].copy_from_slice(order);
            m
        };
        let le_mans = |m: &Menus| m.campaign.careers[REGION_LE_MANS as usize].clone();
        let mut m = with(40, &[70, 45, 40, 50]);
        let c = m.game.grid.start_order;
        m.after_championship_race(&c);
        let k = le_mans(&m);
        assert_eq!(m.screen, LE_MANS_RESULTS);
        assert_eq!((k.round, k.best_place_in_class, k.note_sum), (0, [2, 0, 0], 0));
        assert_eq!(m.n24h_result[..4], [70, 45, 40, 50]);
        let mut m = with(40, &[70, 40, 45]);
        m.campaign.careers[REGION_LE_MANS as usize].best_place_in_class = [2, 0, 0];
        m.n24h_result_per_class();
        let k = le_mans(&m);
        assert_eq!((k.round, k.best_place_in_class), (1, [1, 0, 0]));
        assert!(!m.campaign.extra_offers[0]);
        let mut m = with(5, &[5, 70, 40]);
        m.n24h_result_per_class();
        let k = le_mans(&m);
        assert_eq!((k.round, k.best_place_in_class, k.note_sum), (3, [0, 0, 1], 100));
        assert!(m.campaign.extra_offers[0]);
        let mut m = with(61, &[62, 63, 61]);
        m.campaign.careers[REGION_LE_MANS as usize].best_place_in_class = [0, 2, 0];
        m.campaign.careers[REGION_LE_MANS as usize].round = 2;
        m.n24h_result_per_class();
        let k = le_mans(&m);
        assert_eq!((k.round, k.best_place_in_class), (0, [0, 2, 0]));
        let mut m = with(30, &[30, 40]);
        m.n24h_result_per_class();
        let k = le_mans(&m);
        assert_eq!((k.round, k.best_place_in_class, k.note_sum), (0, [0, 0, 0], 100));
    }

    #[test]
    fn mean_lowers_warns_and_after_dismisses() {
        assert_eq!(
            tier_thresholds(1),
            Thresholds {
                mean_notice: 57,
                round_notice: 5,
                dismiss_mean: 57,
                dismiss_round: 8
            }
        );
        assert_eq!(tier_thresholds(0x14).dismiss_round, 71, "no position");
        let base = || {
            let mut c = Championship::default();
            c.player_team = 1;
            c
        };
        let classes = |c: &Championship| c.emails.iter().map(|e| (e.class, e.team)).collect::<Vec<_>>();
        let mut r = crate::attract_24h::CrtRand::default();
        let mut c = base();
        c.round = 4;
        c.note_sum = 250;
        assert!(!c.warn_or_dismisses(&mut r));
        assert_eq!(classes(&c), vec![(2, 1)]);
        assert_eq!(c.player_team, 1);
        let mut c = base();
        c.round = 4;
        c.note_sum = 285;
        assert!(!c.warn_or_dismisses(&mut r));
        assert!(c.emails.is_empty());
        let mut c = base();
        c.round = 7;
        c.note_sum = 400;
        c.promised_team = Some(2);
        assert!(c.warn_or_dismisses(&mut r));
        assert_eq!(classes(&c), vec![(3, 1), (9, 2)]);
        assert_eq!(c.player_team, 0);
        assert_eq!(c.promised_team, None);
        let mut c = base();
        c.round = 9;
        c.note_sum = 0;
        assert!(!c.warn_or_dismisses(&mut r));
        assert!(c.emails.is_empty());
    }

    #[test]
    fn standings_sorts_per_points_and_enter_lap_to_13() {
        let mut m = Menus::default();
        m.campaign.standings = [(42, 0), (34, 4), (47, 6), (40, 3), (49, 10)]
            .iter()
            .map(|&(team_id, points)| Standing { team_id, points })
            .collect();
        let o: Vec<(usize, u8)> = m
            .campaign
            .sorted_standings()
            .iter()
            .map(|(s, e)| (*s, e.team_id))
            .collect();
        assert_eq!(o, [(4, 49), (2, 47), (1, 34), (3, 40), (0, 42)]);
        m.go_to(CHAMPIONSHIP_SEASON);
        m.go_to(STANDINGS);
        m.run_step(Input::Return);
        assert_eq!(m.screen, STANDINGS, "Escape does nothing");
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
    }

    /// `FUN_10051370` on entry, only in Endurance: `+0x20e60` = the round's rain and `FUN_10025600`
    /// (the tyres it asks for; two slicks stay as they were). In Sprint it touches nothing.
    #[test]
    fn the_13_in_endurance_sets_the_round_rain_and_tyres() {
        let mut m = Menus::default();
        m.campaign.region = 1;
        m.campaign.careers[1].round = 2;
        m.campaign.seasons[1].rounds[2].e60 = 0;
        m.game.adjustments.tires = Tires::Soft;
        m.go_to(CHAMPIONSHIP_SEASON);
        assert_eq!(m.game.rain_20e60, 0);
        assert_eq!(m.game.adjustments.tires, Tires::Rain, "rain 0 → Wets");
        m.campaign.seasons[1].rounds[2].e60 = 3;
        m.game.adjustments.tires = Tires::Hard;
        m.go_to(CHAMPIONSHIP_SEASON);
        assert_eq!(m.game.adjustments.tires, Tires::Hard, "dry with slicks: the chosen ones stay");
        let mut s = Menus::default();
        s.campaign.seasons[0].rounds[0].e60 = 0;
        s.game.rain_20e60 = 7;
        s.game.adjustments.tires = Tires::Soft;
        s.go_to(CHAMPIONSHIP_SEASON);
        assert_eq!((s.game.rain_20e60, s.game.adjustments.tires), (7, Tires::Soft), "Sprint");
    }

    #[test]
    fn the_15_ignores_arrows_and_escape() {
        let mut m = Menus::default();
        m.go_to(STANDINGS);
        for e in [
            Input::Top,
            Input::Low,
            Input::Left,
            Input::Right,
            Input::Return,
        ] {
            let p = m.run_step(e);
            assert_eq!(m.screen, STANDINGS);
            assert!(p.is_empty(), "{e:?} returned {p:?}");
        }
    }

    #[test]
    fn after_race_15_reads_active_career_round() {
        let mut m = Menus::default();
        m.campaign.careers[0].round = 3;
        m.campaign.careers[1].round = 7;
        m.campaign.region = 1;
        assert_eq!(m.campaign.round, 7);
        m.campaign.region = 0;
        assert_eq!(m.campaign.round, 3);
    }

    fn test_standings(m: &mut Menus, pairs: &[(u8, u32)]) {
        m.campaign.standings = pairs
            .iter()
            .map(|&(team_id, points)| Standing { team_id, points })
            .collect();
    }

    #[test]
    fn screen_30_champion_goes_to_34() {
        let mut m = Menus::default();
        m.campaign.player_team = 47;
        test_standings(&mut m, &[(42, 3), (47, 90), (34, 4)]);
        let p = m.go_to(SEASON_RESULTS);
        assert!(
            p.contains(&Request::Sound(RESULT_SOUND)),
            "plays crowdcheer"
        );
        assert_eq!(screen_background(SEASON_RESULTS), Some("no4.f24"));
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SPRINT_TROPHY);
        assert_eq!(
            m.campaign.player_team, 47,
            "the champion keeps the team"
        );
        assert!(!m.campaign.extra_offers[2], "no offer in the Sprint");

        let mut m = Menus::default();
        m.campaign.player_team = 47;
        test_standings(&mut m, &[(42, 3), (47, 90), (34, 4)]);
        m.go_to(SEASON_RESULTS);
        let p = m.run_step(Input::Return);
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!(m.screen, SPRINT_TROPHY, "Escape leaves like Enter");
        assert!(!m.campaign.extra_offers[2], "team 47 is not < 0x14");

        let mut m = Menus::default();
        m.campaign.region = 1;
        m.campaign.player_team = 12;
        test_standings(&mut m, &[(42, 3), (12, 90), (34, 4)]);
        m.go_to(SEASON_RESULTS);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SPRINT_TROPHY);
        assert!(m.campaign.extra_offers[2], "Endurance with team < 0x14");
    }

    #[test]
    fn screen_30_who_is_not_champion_loses_team() {
        let mut m = Menus::default();
        m.campaign.player_team = 42;
        m.campaign.round = 10;
        test_standings(&mut m, &[(42, 3), (47, 90)]);
        m.go_to(SEASON_RESULTS);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, MAIN_MENU, "without offers: the season restarts");
        assert_eq!(m.campaign.player_team, 0);
        assert_eq!(m.campaign.round, 0);

        let mut m = Menus::default();
        m.campaign.player_team = 42;
        test_standings(&mut m, &[(42, 3), (47, 90)]);
        m.campaign.emails = vec![Email {
            class: 6,
            team: 0x31,
            ..Email::default()
        }];
        m.go_to(SEASON_RESULTS);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL_LIST, "with an offer it goes to the e-mail list");
        assert_eq!(m.campaign.player_team, 0);
    }

    #[test]
    fn screen_30_promised_team_passes_from_player() {
        let mut m = Menus::default();
        m.teams_that_exist = (1..=90).collect();
        m.campaign.player_team = 42;
        m.campaign.promised_team = Some(55);
        test_standings(&mut m, &[(42, 3), (47, 90)]);
        m.go_to(SEASON_RESULTS);
        let mut esc = m.clone();
        m.run_step(Input::Confirm);
        // The *End of Season*: 5 s still on 30, the keys (except Esc) do not count.
        assert_eq!(m.end_of_season_notice, Some(0.0));
        assert_eq!(m.screen, SEASON_RESULTS);
        assert_eq!(m.end_of_season_notice_scene().map(|c| c.background), Some("lose.f24"));
        m.run_step(Input::Confirm);
        assert!(m.advance_end_of_season_notice(4.9).is_empty());
        assert_eq!(m.screen, SEASON_RESULTS);
        m.advance_end_of_season_notice(0.1);
        assert_eq!(m.end_of_season_notice, None);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        // Leaving with Esc, Esc is down and the notice does not wait.
        esc.run_step(Input::Return);
        assert_eq!(esc.end_of_season_notice, None);
        assert_eq!(esc.screen, CHAMPIONSHIP_SEASON);
        assert_eq!(m.campaign.player_team, 55);
        assert_eq!(m.campaign.promised_team, None, "the flag goes back to 0");
        assert_eq!(
            m.campaign.standings.last().map(|s| s.team_id),
            Some(55),
            "the new grid ends with the player"
        );
    }

    #[test]
    fn demo_lap_to_main_menu() {
        let mut m = Menus::default();
        m.go_to(SELECT_TRACK);
        m.game.session_kind = 8;
        m.after_demo();
        assert_eq!(m.screen, MAIN_MENU);
        assert_eq!(m.blocks[MAIN_MENU as usize].sub_state, 0);
        m.go_to(SELECT_TRACK);
        m.game.session_kind = 0;
        assert!(m.after_demo().is_empty());
        assert_eq!(m.screen, SELECT_TRACK, "outside type 8 nothing changes");
    }

    #[test]
    fn screen_31_after_24h() {
        let mut m = Menus::default();
        m.game.session_kind = 5;
        let ids: Vec<u32> = (1..=30).collect();
        let p = m.after_championship_race(&ids);
        assert_eq!(m.screen, LE_MANS_RESULTS);
        assert!(p.contains(&Request::Sound(RESULT_SOUND)));
        assert_eq!(m.n24h_result.len(), LE_MANS_RESULT_LINES);
        assert_eq!(m.n24h_result[0], 1);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, TROPHY_LE_MANS);

        let mut m = Menus::default();
        m.game.session_kind = 5;
        m.after_championship_race(&ids);
        let p = m.run_step(Input::Return);
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!(m.screen, TROPHY_LE_MANS, "Escape leaves like Enter");
    }

    fn go_and_confirms(m: &mut Menus, target: usize) -> Vec<Request> {
        let mut out = Vec::new();
        for _ in 0..target {
            out.extend(m.run_step(Input::Low));
        }
        out.extend(m.run_step(Input::Confirm));
        out
    }

    fn choose(m: &mut Menus, i: usize) -> Vec<Request> {
        m.mut_block().selected = i;
        m.run_step(Input::Confirm)
    }


    #[test]
    fn the_50_screen_table_is_consistent() {
        assert_eq!(SCREENS.len(), SCREEN_NUMBER);
        for (i, e) in SCREENS.iter().enumerate() {
            assert_eq!(e.number as usize, i, "{}: number out of order", e.name);
            assert!(!e.name.is_empty(), "screen {i} without a name");
            for (which, a) in [("update", e.update), ("drawing", e.drawing)] {
                assert!(
                    (0x1000_0000..0x101f_3200).contains(&a),
                    "screen {i} ({which}): address {a:#x} outside the image of frontend.dll"
                );
            }
            let mj = MULTIPLAYER_SCREENS.contains(&e.number);
            assert_eq!(
                e.scope == Scope::Multiplayer,
                mj,
                "screen {i}: wrong scope (multiplayer {MULTIPLAYER_SCREENS:?})"
            );
            if mj {
                assert!(
                    e.items.is_empty(),
                    "a multiplayer screen should have no items"
                );
            }
        }
        assert_eq!(SCREENS[0].items.len(), 6);
        assert_eq!(SCREENS[0].visible, 5);
        assert_eq!(SCREENS[0].style, 2);
    }

    #[test]
    fn screen_23_and_from_multiplayer_and_no_game_la_item_carries() {
        let e = &SCREENS[23];
        assert_eq!(e.scope, Scope::Multiplayer);
        assert!(MULTIPLAYER_SCREENS.contains(&23));
        assert_eq!(e.background, Some("no4.f24"));
        assert!(e.items.is_empty());
        assert!(e.texts.contains(&"Car Not Available"));
        for o in SCREENS.iter().filter(|o| o.scope == Scope::Game) {
            for it in o.items {
                assert_ne!(
                    it.action,
                    Action::Screen(23),
                    "screen {} has an item leading to 23 (multiplayer)",
                    o.number
                );
            }
        }
    }

    #[test]
    fn screens_with_constructor_use_main_menu_font() {
        let measured = [
            0, 1, 2, 3, 5, 6, 8, 10, 13, 15, 16, 18, 19, 20, 21, 22, 24, 25, 26, 28, 29, 30, 31,
            32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 44, 45, 46,
        ];
        for n in measured {
            assert_eq!(SCREENS[n].style, 2, "screen {n}");
        }
    }

    #[test]
    fn table_addresses_match_with_frontend_map() {
        for (e, up, draw) in [
            (0u8, 0x1004_8290u32, 0x1004_8730u32),
            (1, 0x1003_0790, 0x1003_07e0),
            (8, 0x1002_fad0, 0x1002_fb60),
            (11, 0x1003_b450, 0x1003_b7a0),
            (18, 0x1003_cd40, 0x1003_d1c0),
            (40, 0x1005_1a30, 0x1005_1c60),
            (41, 0x1003_44f0, 0x1003_4620),
            (42, 0x1004_c660, 0x1004_ca60),
            (44, 0x1004_8bd0, 0x1004_8ce0),
        ] {
            let d = &SCREENS[e as usize];
            assert_eq!((d.update, d.drawing), (up, draw), "screen {e}");
        }
    }

    #[test]
    fn select_mode_has_amateur_professional_and_output() {
        let mut m = Menus::default();
        m.go_to(SELECT_MODE);
        let r: Vec<_> = m.items().iter().map(|i| i.label).collect();
        assert_eq!(
            r,
            vec![
                Label::Fixed("Amateur"),
                Label::Fixed("Professional"),
                Label::Fixed("Main Menu")
            ]
        );
        let mut p = Vec::new();
        m.execute(Action::ModeLeMans(1), &mut p);
        assert_eq!(m.game.mode_le_mans, 1);
        assert_eq!(m.screen, EMAIL_LIST);
        m.go_to(CHAMPIONSHIP);
        m.go_to(SELECT_MODE);
        assert_eq!(m.items()[2].action, Action::Screen(CHAMPIONSHIP));
    }

    #[test]
    fn championship_28_writes_endurance_eb30_and_restarts_season() {
        let mut m = Menus::default();
        m.go_to(CHAMPIONSHIP);
        m.mut_block().selected = 0;
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.campaign.region), (SELECT_MODE, 1));
        assert!(m.campaign.emails.is_empty());
        m.execute(Action::ModeLeMans(1), &mut Vec::new());
        assert_eq!(m.screen, EMAIL_LIST, "the original's 12 opens on the list");
        assert_eq!((m.campaign.careers[1].mode_eb30, m.game.mode_le_mans), (1, 1));
        assert_eq!(m.campaign.emails.len(), 2);
        assert_eq!(m.game.mode_le_mans_1024de40, 0);
        m.campaign.emails.pop();
        m.go_to(CHAMPIONSHIP);
        m.go_to(SELECT_MODE);
        m.execute(Action::ModeLeMans(1), &mut Vec::new());
        assert_eq!(m.campaign.emails.len(), 1);
        m.go_to(CHAMPIONSHIP);
        m.go_to(SELECT_MODE);
        m.execute(Action::ModeLeMans(0), &mut Vec::new());
        assert_eq!((m.campaign.careers[1].mode_eb30, m.campaign.emails.len()), (0, 2));
        m.campaign.careers[1].mode_eb30 = 1;
        m.campaign.new_season(1, &mut m.game.attract_prng);
        assert_eq!(m.campaign.careers[1].mode_eb30, 1);
    }

    #[test]
    fn the_24_hours_has_its_offer_box_and_welcome_aboard() {
        let mut m = Menus::default();
        m.campaign.careers[0].emails = vec![Email::default()];
        go_and_confirms(&mut m, 0);
        assert_eq!(m.screen, SELECT_MODE);
        assert_eq!(m.campaign.region, REGION_LE_MANS);
        assert_eq!(m.campaign.stage, 0x19);
        let teams: Vec<_> = m
            .campaign
            .emails
            .iter()
            .map(|e| (e.class, e.team))
            .collect();
        assert_eq!(teams, [(7, 0x31), (7, 0x2d)]);
        assert_eq!(m.campaign.careers[0].emails.len(), 1);
        m.execute(Action::ModeLeMans(0), &mut Vec::new());
        assert_eq!(m.screen, EMAIL_LIST);
        assert_eq!(m.item_text(&m.items()[0]), "GT2 Offer");
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL);
        let r: Vec<_> = m.items().iter().map(|i| i.action).collect();
        assert_eq!(
            r,
            [Action::SignTeam, Action::Screen(17), Action::Screen(EMAIL_LIST)]
        );
        m.run_step(Input::Confirm);
        let mut c = m.box_.expect("box");
        c.affirmative = true;
        m.box_ = Some(c);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL_LIST);
        assert_eq!(m.previous, SELECT_MODE);
        assert_eq!(m.campaign.player_team, 0x31);
        assert_eq!(m.campaign.stage, 0);
        assert_eq!(m.campaign.emails.len(), 1);
        assert_eq!(m.campaign.emails[0].subject, "GT2 Welcome Aboard!");
        m.run_step(Input::Confirm);
        assert_eq!(m.items()[0].action, Action::Screen(LE_MANS_TRACK));
        for e in [1u8, 5, 40, 70] {
            let mut c = Championship::default();
            c.careers[1].player_team = e;
            c.open_le_mans(&mut crate::attract_24h::CrtRand::with_seed(u32::from(e)));
            let v: Vec<u8> = c.emails.iter().map(|m| m.team).collect();
            assert!(v.contains(&e) && v.len() >= 2, "{e}: {v:?}");
        }
    }

    #[test]
    fn amateur_or_professional_resume_the_race_saved_midway() {
        let mut m = Menus::default();
        m.current_save_name = "DUKE".into();
        m.snapshots_le_mans = [false, true];
        m.go_to(SELECT_MODE);
        let mut p = Vec::new();
        m.execute(Action::ModeLeMans(1), &mut p);
        // With the `.lmp` saved, *Professional* is *Load Pro Le Mans*: the save stays the same.
        assert_eq!(p, vec![Request::ResumeLeMans(1)]);
        assert_eq!(m.current_save_name, "DUKE");
        assert_eq!(m.screen, SELECT_MODE);
        // Without the `.lma`, *Amateur* starts a new one (goes to the e-mail list).
        let mut p = Vec::new();
        m.execute(Action::ModeLeMans(0), &mut p);
        assert!(!p.contains(&Request::ResumeLeMans(0)));
        assert_eq!(m.screen, EMAIL_LIST);
    }

    /// **Improvement (with the autosave):** choosing *Le Mans* on the main menu (first item) no
    /// longer sets the save to `"default"` (`0x1003eeb0`/`0x1003ef3f` in the original).
    #[test]
    fn le_mans_from_the_main_menu_keeps_the_save_in_use() {
        let mut m = Menus::default();
        m.current_save_name = "DUKE".into();
        m.blocks[MAIN_MENU as usize].selected = 0;
        m.go_to(SELECT_MODE);
        m.execute(Action::ModeLeMans(0), &mut Vec::new());
        assert_eq!(m.current_save_name, "DUKE");
    }

    #[test]
    fn the_game_loaded_at_startup_shows_no_message_and_keeps_the_screen() {
        let mut m = Menus::default();
        let screen = m.screen;
        m.apply_loaded_game("DUKE", Championship::default());
        assert_eq!(m.current_save_name, "DUKE");
        assert_eq!((m.screen, m.message), (screen, None));
    }

    #[test]
    fn select_mode_shows_load_only_with_snapshots_and_outside_championship() {
        let mut m = Menus::default();
        m.current_save_name = "DUKE".into();
        m.snapshots_le_mans = [false, true];
        m.go_to(SELECT_MODE);
        let it = m.items();
        assert_eq!(it.len(), 4);
        assert_eq!(m.item_text(&it[2]), "Load Pro Le Mans - DUKE");
        assert_eq!(m.item_text(&it[3]), "Main Menu");
        m.snapshots_le_mans = [true, true];
        let it = m.items();
        assert_eq!(it.len(), 5);
        assert_eq!(it[2].action, Action::LoadLeMans(0));
        assert_eq!(it[3].action, Action::LoadLeMans(1));
        let mut p = Vec::new();
        m.execute(Action::LoadLeMans(1), &mut p);
        assert_eq!(p, vec![Request::ResumeLeMans(1)]);
        assert!(m.resumed_le_mans(None).is_empty());
        assert!(m.resumed_le_mans(Some(&[0; 0x1b8])).is_empty());
        let mut j = Game {
            session_kind: 5,
            track_number: 7,
            mode_le_mans: 1,
            player_car: 2,
            factors: [0.1, 0.2, 0.3, 0.4],
            day_hour: 0xc4e0,
            ..Game::default()
        };
        j.grid.car_number = 2;
        j.grid.cars[..2].copy_from_slice(&[2, 5]);
        j.grid.start_order[..2].copy_from_slice(&[5, 2]);
        (j.fields.e44, j.fields.e54) = (0x5460, 120);
        let p = m.resumed_le_mans(Some(&j.race_header()));
        assert!(p.contains(&Request::OpenRace));
        assert_eq!((m.game.session_kind, m.game.mode_le_mans, m.game.players), (5, 1, 1));
        assert_eq!((&m.game.grid, m.game.factors), (&j.grid, j.factors));
        assert_eq!(m.game.race_header(), j.race_header());
        let mut m = Menus::default();
        m.snapshots_le_mans = [true, true];
        m.go_to(CHAMPIONSHIP);
        m.go_to(SELECT_MODE);
        assert_eq!(m.items().len(), 3);
    }

    #[test]
    fn known_items_has_original_destinations() {
        let destinations: Vec<Action> = ITEMS_MAIN_MENU.iter().map(|i| i.action).collect();
        assert_eq!(
            destinations,
            vec![
                Action::Screen(SELECT_MODE),
                Action::Screen(ARCADE),
                Action::Screen(CHAMPIONSHIP),
                Action::Screen(DRIVER_HISTORY),
                Action::Screen(OPTIONS),
                Action::ConfirmOutput,
            ]
        );
        // O Options (44) → 1/2/3/8/0 (o `DESIGN` 2.6.2).
        let destinations: Vec<Action> = OPTIONS_ITEMS.iter().map(|i| i.action).collect();
        assert_eq!(
            destinations,
            vec![
                Action::Screen(VIDEO_OPTIONS),
                Action::Screen(SOUND_OPTIONS),
                Action::Screen(CONTROLLER_OPTIONS),
                Action::Screen(VIDEO_DETAIL),
                Action::Screen(PLAYER_NAME),
                Action::Screen(MAIN_MENU),
            ]
        );
        // O Arcade (41) → 10/10/11/0 (o `DESIGN` 2.8).
        let destinations: Vec<Action> = ARCADE_ITEMS.iter().map(|i| i.action).collect();
        assert_eq!(
            destinations,
            vec![
                Action::Cup { time_attack: false },
                Action::Cup { time_attack: true },
                Action::Screen(SELECT_CAR),
                Action::Screen(MAIN_MENU),
            ]
        );
        // `FUN_10034710`: style 2 and 5 visible rows.
        assert_eq!((SCREENS[41].number, SCREENS[41].style, SCREENS[41].visible), (41, 2, 5));
        assert_eq!((SCREENS[25].number, SCREENS[25].style, SCREENS[25].visible), (25, 2, 5));
        assert_eq!((SCREENS[26].number, SCREENS[26].style, SCREENS[26].visible), (26, 2, 5));
        let known = SCREENS
            .iter()
            .flat_map(|e| e.items)
            .filter(|i| i.action != Action::WithoutAction)
            .count();
        assert!(known >= 20, "items with a known destination: {known}");
    }

    #[test]
    fn identified_backgrounds_are_pck_resources() {
        for e in SCREENS.iter() {
            if let Some(name) = e.background {
                let s = frontend_flows::sprite_per_name(name)
                    .unwrap_or_else(|| panic!("background {name} is not in the sprite table"));
                assert_eq!(
                    s.kind,
                    frontend_flows::ResourceKind::F24,
                    "{name} is not a .f24"
                );
            }
        }
        assert_eq!(screen_background(MAIN_MENU), Some("no4.f24"));
        assert_eq!(screen_background(ARCADE), Some("no2.f24"));
        assert_eq!(screen_background(OPTIONS), Some("no3.f24"));
        assert_eq!(screen_background(VIDEO_DETAIL), Some("loadsave.f24"));
        assert_eq!(screen_background(SELECT_TRACK), Some("track.f24"));
        assert_eq!(screen_background(SAVE_GAME_LIST), Some("loadsave.f24"));
        assert_eq!(screen_background(LE_MANS_TRACK), Some("track.f24"));
        assert_eq!(screen_background(EMAIL_LIST), Some("laptop.f24"));
        assert_eq!(screen_background(EMAIL), Some("laptop.f24"));
        assert_eq!(screen_background(PLAYER_NAME), Some("lang.f24"));
        assert_eq!(screen_background(SAVE_GAME_NAME), Some("no2.f24"));
        assert_eq!(screen_background(STANDINGS), Some("no4.f24"));
        assert_eq!(screen_background(SEASON_RESULTS), Some("no4.f24"));
        assert_eq!(screen_background(LE_MANS_RESULTS), Some("no4.f24"));
        // O 32 (a demo, `FUN_1003a700`): `DAT_1024ff40 + 0x2e8` = id 62 = track.
        assert_eq!(
            screen_background(crate::select_track_demo::SELECT_TRACK_DEMO),
            Some("track.f24")
        );
        for e in [21u8, 38, 43, 47, 48, 49] {
            assert_eq!(screen_background(e), None, "screen {e} sets no background");
        }
    }

    #[test]
    fn messages_are_original_11() {
        assert_eq!(MESSAGES.len(), 11);
        assert_eq!(MESSAGES[0], "Game Loaded OK");
        assert_eq!(MESSAGES[7], "Replay Saved OK");
        assert_eq!(MESSAGES[10], "File Exists / Choose Another Filename");
        let mut m = menus();
        let p = m.show_message(1);
        assert_eq!(p, vec![Request::Message(1)]);
        assert_eq!(m.message, Some(1));
    }

    #[test]
    fn message_lasts_3_seconds_and_blocks_input() {
        let mut m = menus();
        let screen = m.screen;
        let sel = m.block().selected;
        m.show_message(1);
        assert!(m.run_step(Input::Low).is_empty());
        assert_eq!((m.screen, m.block().selected), (screen, sel));
        assert!(m.message_step(2999).is_empty());
        assert_eq!(m.message, Some(1));
        assert!(m.message_step(1).is_empty());
        assert_eq!(m.message, None);
    }

    #[test]
    fn save_before_of_exit_exits_when_message_closes() {
        let mut m = menus();
        m.box_ = Some(Box {
            action: BoxAction::SaveBeforeOfExit,
            affirmative: true,
            second: true,
        });
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SAVE_GAME_LIST);
        assert!(m.saved("DUKE", true).contains(&Request::Message(1)));
        assert_eq!(m.screen, SAVE_GAME_LIST);
        assert!(m.message_step(2999).is_empty());
        assert_eq!(m.message_step(1), vec![Request::Exit]);
        let mut m = menus();
        m.box_ = Some(Box {
            action: BoxAction::SaveBeforeOfExit,
            affirmative: true,
            second: true,
        });
        m.run_step(Input::Confirm);
        m.saved("DUKE", false);
        assert!(!m.exit_after_of_save);
        assert!(m.message_step(3000).is_empty());
    }

    #[test]
    fn load_one_game_in_screen_20() {
        let mut m = menus();
        m.player_name = "ANA".into();
        m.saved_games = vec!["ANA".into(), "DUKE".into()];
        m.execute(Action::OpenSave(SaveMode::Load), &mut Vec::new());
        let before = m.previous;
        m.run_step(Input::Low);
        let p = m.run_step(Input::Confirm);
        assert_eq!(p, vec![Request::LoadNamed("DUKE".into())]);
        let c = Championship {
            region: 1,
            ..Championship::default()
        };
        let p = m.loaded("DUKE", Some(c));
        assert!(p.contains(&Request::Message(0)));
        assert_eq!(
            (m.screen, m.campaign.region, m.player_name.as_str()),
            (before, 1, "ANA")
        );
        m.message = None;
        m.execute(Action::OpenSave(SaveMode::Load), &mut Vec::new());
        assert!(m.loaded("ANA", None).contains(&Request::Message(3)));
        assert_eq!(m.screen, before);
    }

    #[test]
    fn clear_one_game_in_screen_20() {
        let mut m = menus();
        m.saved_games = vec!["ANA".into(), "DUKE".into()];
        m.execute(Action::OpenSave(SaveMode::Erase), &mut Vec::new());
        let before = m.previous;
        m.run_step(Input::Confirm);
        assert_eq!(m.box_.map(|c| c.action), Some(BoxAction::Erase));
        m.run_step(Input::Left);
        assert_eq!(
            m.run_step(Input::Confirm).last(),
            Some(&Request::EraseNamed("ANA".into()))
        );
        assert!(m.cleared("ANA", true).contains(&Request::Message(2)));
        assert_eq!(
            (m.screen, m.saved_games.clone()),
            (before, vec!["DUKE".to_string()])
        );
        assert!(m.cleared("DUKE", false).contains(&Request::Message(5)));
    }

    #[test]
    fn new_game_46_requests_name_and_restarts_career() {
        let mut m = menus();
        m.player_name = "DUKE".into();
        m.current_save_name = "GAME1".into();
        m.campaign.region = 1;
        m.go_to(SAVE_GAME_NAME);
        m.execute(Action::NewGame, &mut Vec::new());
        assert_eq!(m.box_.map(|c| c.action), Some(BoxAction::NewGame));
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        assert_eq!(m.save_name.as_deref(), Some("DUKE"));
        m.written_char('!');
        assert_eq!(m.save_name, None);
        assert_eq!(m.current_save_name, "GAME1", "cancelling leaves the save alone");
        // Cancelling after typing: the next *Yes* resumes the text (`DAT_101e2d84`).
        m.execute(Action::NewGame, &mut Vec::new());
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        m.written_char('#');
        m.written_char('!');
        m.execute(Action::NewGame, &mut Vec::new());
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        assert_eq!(m.save_name.as_deref(), Some("DUK"), "resumes what was left");
        m.written_char('!');
        // Leaving and coming back to 46 copies the player name again.
        m.go_to(DRIVER_HISTORY);
        m.go_to(SAVE_GAME_NAME);
        m.execute(Action::NewGame, &mut Vec::new());
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        assert_eq!(m.save_name.as_deref(), Some("DUKE"), "on entry it copies the name");
        for _ in 0..4 {
            m.written_char('#');
        }
        m.written_char('A');
        m.written_char('^');
        assert_eq!(m.screen, SAVE_GAME_NAME);
        m.written_char('B');
        m.written_char('^');
        assert_eq!(
            (m.screen, m.player_name.as_str(), m.campaign.region),
            (MAIN_MENU, "AB", 0)
        );
        assert_eq!(m.current_save_name, "default", "0x1004617a resets the save to default");
    }

    /// **Improvement (the screen 45 counter):** in the original the name counter (`DAT_101e2d04`)
    /// is only recomputed on entering 45, while the text (`DAT_101ed2e0`) is copied again on every
    /// *Change Driver Name*; after cancelling or a code, the next keys write in the wrong place. The
    /// rewrite always starts both from the player name.
    #[test]
    fn change_driver_name_always_reopens_with_full_name() {
        let mut m = menus();
        m.player_name = "DUKE".into();
        m.go_to(DRIVER_HISTORY);
        m.execute(Action::ChangeName, &mut Vec::new());
        m.written_char('#');
        m.written_char('#');
        m.written_char('!');
        m.execute(Action::ChangeName, &mut Vec::new());
        m.written_char('X');
        assert_eq!(m.save_name.as_deref(), Some("DUKEX"), "the original would show DUX");
        m.written_char('!');
        m.execute(Action::ChangeName, &mut Vec::new());
        for _ in 0..4 {
            m.written_char('#');
        }
        for c in "makeitpeasy".chars() {
            m.written_char(c);
        }
        m.written_char('^');
        m.advance_code(1.1);
        assert_eq!((m.screen, m.player_name.as_str()), (DRIVER_HISTORY, "DUKE"));
        m.execute(Action::ChangeName, &mut Vec::new());
        m.written_char('#');
        assert_eq!(m.save_name.as_deref(), Some("DUK"), "# deletes the last letter at once");
    }

    #[test]
    fn change_driver_name_45_changes_name() {
        let mut m = menus();
        m.player_name = "DUKE".into();
        m.go_to(DRIVER_HISTORY);
        m.execute(Action::ChangeName, &mut Vec::new());
        assert_eq!(m.save_name.as_deref(), Some("DUKE"));
        m.written_char('2');
        m.written_char('^');
        assert_eq!(
            (m.screen, m.player_name.as_str(), m.save_name.clone()),
            (DRIVER_HISTORY, "DUKE2", None)
        );
        m.execute(Action::ChangeName, &mut Vec::new());
        for _ in 0..5 {
            m.written_char('#');
        }
        for c in "SPEEDO2".chars() {
            m.written_char(c);
        }
        m.written_char('^');
        assert_eq!(m.player_name, "DUKE2");
        m.execute(Action::ChangeName, &mut Vec::new());
        m.written_char('!');
        assert_eq!(m.save_name, None);
    }

    #[test]
    fn view_car_14_shows_team_view_and_tests_car() {
        let mut m = menus();
        m.campaign.view_team = 0x31;
        m.go_to(VIEW_CAR);
        assert_eq!(m.shown_car(), 0x31);
        assert_eq!(m.screen_video(VIEW_CAR).as_deref(), Some("49.avi"));
        m.run_step(Input::Confirm);
        assert_eq!(m.page(), 1);
        let box_ = m.game.adjustments.box_;
        m.run_step(Input::Right);
        assert_ne!(m.game.adjustments.box_, box_);
        m.run_step(Input::Return);
        assert_eq!(m.page(), 0);
        m.run_step(Input::Return);
        assert_eq!(m.screen, EMAIL);
        m.go_to(VIEW_CAR);
        m.run_step(Input::Confirm);
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
        assert_eq!(
            (
                m.game.track_number,
                m.game.player_car,
                m.game.day_hour,
                m.game.state
            ),
            (4, 0x31, 0xc4e0, Door::Race)
        );
    }

    #[test]
    fn the_17_and_24_hours_view_car() {
        let mut m = menus();
        m.view_team_24h = 0x42;
        m.go_to(CAR_SETUP_17);
        assert_eq!(m.shown_car(), 0x42);
        m.run_step(Input::Return);
        assert_eq!((m.screen, m.previous), (EMAIL_LIST, CAR_SETUP_17));
        m.go_to(CAR_SETUP_17);
        m.run_step(Input::Confirm);
        m.run_step(Input::Confirm);
        assert_eq!((m.game.track_number, m.game.player_car), (7, 0x42));
    }


    const TEST_LAP: [i32; 8] = [1, 2, 60, 120, 180, 240, 270, 298];

    fn telemetry_data(n: usize) -> TelemetryData {
        let samples: Vec<TelemetrySample> = (0..n)
            .map(|i| TelemetrySample {
                speed: 40 + i as i32,
                lateral: 0x80 + (i as i32 % 5) * 10 - 20,
                longitudinal: 0x80 + (i as i32 % 7) * 8 - 24,
                position: TEST_LAP[i % 8],
            })
            .collect();
        TelemetryData::from_samples(300, &samples)
    }

    fn no_33(n: usize) -> Menus {
        let mut m = menus();
        for k in m.campaign.careers.iter_mut() {
            k.emails.clear();
        }
        m.open_telemetry(telemetry_data(n));
        m
    }

    #[test]
    fn test_car_14_has_career_pits() {
        let mut m = menus();
        for (region, eb30, pits) in [
            (0, 1, Pits::TurnedOff),
            (1, 0, Pits::Amateur),
            (1, 1, Pits::Professional),
        ] {
            m.campaign.region = region;
            m.campaign.careers[1].mode_eb30 = eb30;
            m.go_to(VIEW_CAR);
            m.mut_block().sub_state = 1;
            let mut p = Vec::new();
            m.view_car_screen(Input::Confirm, &mut p);
            assert_eq!(m.game.track_number, 4);
            assert_eq!(
                (m.game.players, m.game.mode_le_mans),
                (u32::from(region), u32::from(region == 1 && eb30 == 1))
            );
            assert_eq!(m.game.pits(), pits, "region {region} eb30 {eb30}");
            m.game.state = Door::Menus;
        }
    }

    /// `FUN_1001aa00` repeats held ←/→ every 0.1 s; a tap moves at once and restarts the count.
    #[test]
    fn held_arrows_33_repeat_every_tenth() {
        let mut m = no_33(40);
        m.step_with_keys(Input::Right, false, true);
        assert_eq!(m.telemetry_state.cursor, 1, "the tap");
        m.advance_telemetry(0.05);
        m.step_with_keys(Input::Nothing, false, true);
        assert_eq!(m.telemetry_state.cursor, 1, "before 0.1 s");
        m.advance_telemetry(0.06);
        m.step_with_keys(Input::Nothing, false, true);
        assert_eq!(m.telemetry_state.cursor, 2, "at 0.1 s");
        m.advance_telemetry(0.11);
        m.step_with_keys(Input::Nothing, true, true);
        assert_eq!(m.telemetry_state.cursor, 1, "left first");
        m.advance_telemetry(0.11);
        m.step_with_keys(Input::Nothing, false, false);
        assert_eq!(m.telemetry_state.cursor, 1, "no key does not move");
    }

    #[test]
    fn the_33_only_opens_after_test_car_with_samples_that_arrive() {
        assert_eq!(screen_after_test_race(1, 11, 0), TELEMETRY);
        assert_eq!(screen_after_test_race(1, 10, 0), VIEW_CAR);
        assert_eq!(screen_after_test_race(1, 10, 0x19), CAR_SETUP_17);
        assert_eq!(screen_after_test_race(0, 500, 0), SELECT_TRACK);
        let mut m = menus();
        m.game
            .open_race(RaceOrigin::CarSetup {
                track: 4,
                region: 0,
                endurance_eb30: 0,
            });
        m.game.state = Door::Menus;
        m.after_test_race(telemetry_data(40));
        assert_eq!(m.screen, TELEMETRY);
        assert_eq!(m.telemetry_state, TelemetryState::default());
        m.after_test_race(telemetry_data(5));
        assert_eq!(m.screen, VIEW_CAR);
        m.go_to(MAIN_MENU);
        m.game.session_kind = 3;
        assert!(m
            .after_test_race(telemetry_data(40))
            .is_empty());
        assert_eq!(m.screen, MAIN_MENU);
        for e in SCREENS.iter() {
            assert!(e.items.iter().all(|i| i.action != Action::Screen(TELEMETRY)));
        }
    }

    #[test]
    fn screen_33_has_item_back_and_background_no3() {
        let d = &SCREENS[TELEMETRY as usize];
        assert_eq!((d.number, d.style, d.visible), (33, 2, 5));
        assert_eq!(d.items, TELEMETRY_ITEMS);
        assert_eq!(d.items.len(), 1);
        assert_eq!(screen_background(TELEMETRY), Some("no3.f24"));
        assert_eq!(d.texts[0], "Telemetry");
        let r = no_33(20).footer();
        assert_eq!((r.left, r.right), (None, None));
    }

    #[test]
    fn arrows_33_move_cursor_and_brake() {
        let mut m = no_33(40);
        m.telemetry_state.lit_marker = false;
        m.run_step(Input::Left);
        assert_eq!(m.telemetry_state.cursor, 0);
        assert!(m.telemetry_state.lit_marker);
        for _ in 0..100 {
            m.run_step(Input::Right);
        }
        let x = m.telemetry.abscissas();
        let total = m.telemetry.profile_total(&x);
        let c = m.telemetry_state.cursor as usize;
        assert!(x[c + 1] >= total, "stopped where the next one no longer fits");
        assert_eq!(c, 15, "x[16] = 601 no longer fits in the 600 of the axis");
        m.run_step(Input::Left);
        assert_eq!(m.telemetry_state.cursor as usize, c - 1);
        let mut v = no_33(0);
        v.run_step(Input::Right);
        assert_eq!(v.telemetry_state.cursor, 0);
    }

    #[test]
    fn animations_33_swap_panels_to_middle() {
        let mut m = no_33(40);
        m.run_step(Input::Top);
        assert!(m.telemetry_state.left_active);
        assert!(m.telemetry_state.visible_map, "not swapped yet");
        let mut maximum = 0;
        for _ in 0..8 {
            m.advance_telemetry(1.0 / 30.0);
            maximum = maximum.max(m.telemetry_state.deviation);
        }
        assert!(!m.telemetry_state.visible_map, "swapped after π/2");
        assert!(maximum > 250 && maximum <= 300, "maximum shift {maximum}");
        for _ in 0..10 {
            m.advance_telemetry(1.0 / 30.0);
        }
        assert!(!m.telemetry_state.left_active);
        assert_eq!(m.telemetry_state.deviation, 0);

        m.run_step(Input::Low);
        assert_eq!(m.telemetry_curtain(), Some(5));
        for _ in 0..40 {
            m.advance_telemetry(1.0 / 30.0);
        }
        assert!(
            !m.telemetry_state.visible_profile,
            "swapped on reaching 250"
        );
        assert_eq!(m.telemetry_state.sense, -1);
        for _ in 0..40 {
            m.advance_telemetry(1.0 / 30.0);
        }
        assert_eq!(m.telemetry_curtain(), None);
        assert_eq!(m.telemetry_state.alpha, 5.0);
        assert_eq!(m.telemetry_state.sense, 1);
        let before = m.telemetry_state.lit_marker;
        m.advance_telemetry(0.6);
        assert_ne!(m.telemetry_state.lit_marker, before);
    }

    /// Coming from the Championship list (the original's 12, `DAT_101e29a0 == 0xc`), 28 shows
    /// *Back* (to 42 in every language) and *Amateur* returns to the career e-mails.
    #[test]
    fn screen_28_from_championship_list_shows_back_in_every_language() {
        for language in [0u8, 5] {
            let mut m = no_33(40);
            m.options.language = language;
            m.campaign.region = 1;
            m.campaign.round = 3;
            m.campaign.player_team = 0;
            m.campaign.emails = vec![Email { class: 0, team: 0x31, ..Email::default() }];
            m.game.player_car = 0x31;
            m.snapshots_le_mans = [true, true];
            m.run_step(Input::Confirm);
            m.run_step(Input::Return);
            m.run_step(Input::Return);
            assert_eq!((m.screen, m.previous), (SELECT_MODE, EMAIL_LIST));
            let items = m.select_mode_items();
            assert_eq!(items.len(), 3, "no Load items");
            assert_eq!(items[2].action, Action::Screen(CHAMPIONSHIP), "language {language}");
            let mut a = m.clone();
            a.execute(Action::ModeLeMans(0), &mut Vec::new());
            assert_eq!((a.screen, a.previous), (EMAIL_LIST, SELECT_MODE));
        }
        let mut m = Menus::default();
        m.campaign.region = REGION_LE_MANS;
        m.previous = EMAIL_LIST;
        assert_eq!(
            m.select_mode_items().last().map(|i| i.action.clone()),
            Some(Action::Screen(MAIN_MENU))
        );
    }

    /// `UpdateMailScreen`, list, Esc coming from 33 (`DAT_101e29a0 == 0x21`): without a team it
    /// goes to 28 in the Endurance and to 42 in the Sprint (not to 34), with a team to 13. The mark
    /// survives 12 -> 14 -> 12 and is cleared when leaving 12.
    #[test]
    fn list_esc_coming_from_telemetry() {
        for (region, round, team, destination) in [
            (1u8, 3u8, 0u8, SELECT_MODE),
            (0, 3, 0, CHAMPIONSHIP),
            (1, 3, 0x12, CHAMPIONSHIP_SEASON),
        ] {
            let mut m = no_33(40);
            m.campaign.region = region;
            m.campaign.round = round;
            m.campaign.player_team = team;
            m.campaign.emails = vec![Email { class: 0, team: 0x31, ..Email::default() }];
            m.game.player_car = 0x31;
            m.run_step(Input::Confirm);
            assert_eq!(m.screen, EMAIL);
            assert!(m.email_from_telemetry);
            m.go_to(VIEW_CAR);
            m.go_to(EMAIL);
            m.run_step(Input::Return);
            assert_eq!(m.screen, EMAIL_LIST);
            m.run_step(Input::Return);
            assert_eq!(m.screen, destination, "region {region} team {team}");
            assert!(!m.email_from_telemetry);
        }
        // Without going through 33, the same case goes to 34.
        let mut m = menus();
        m.campaign.region = 1;
        m.campaign.round = 3;
        m.campaign.emails = vec![Email { class: 0, team: 0x31, ..Email::default() }];
        m.go_to(EMAIL_LIST);
        m.run_step(Input::Return);
        assert_eq!(m.screen, 0x22);
    }

    /// `UpdateMailScreen`, list: when fired (round > 1, no team) only *Bye Bye!* (class 3) opens;
    /// with round 1 or with a team everything opens.
    #[test]
    fn fired_only_bye_bye_opens() {
        let inbox = vec![
            Email { class: 0, team: 0x31, ..Email::default() },
            Email { class: 3, team: 0x22, ..Email::default() },
        ];
        let mut m = menus();
        m.campaign.round = 2;
        m.campaign.emails = inbox.clone();
        m.go_to(EMAIL_LIST);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL_LIST, "the offer does not open");
        assert!(!m.campaign.emails[0].read);
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL, "Bye Bye opens");
        for (round, team) in [(1u8, 0u8), (5, 0x22)] {
            let mut m = menus();
            m.campaign.round = round;
            m.campaign.player_team = team;
            m.campaign.emails = inbox.clone();
            m.go_to(EMAIL_LIST);
            m.run_step(Input::Confirm);
            assert_eq!(m.screen, EMAIL, "round {round} team {team}");
        }
    }

    /// `FUN_1001b200`: in both mailboxes (Championship and 24 Hours, list and open e-mail) every key
    /// plays `0xc` once, even one that does nothing, and no other sound.
    #[test]
    fn mail_plays_0xc_on_every_key() {
        let sounds = |p: &[Request]| {
            p.iter()
                .filter_map(|x| match x {
                    Request::Sound(s) => Some(*s),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // When the screen changes the screen change sound joins (`FUN_10028050`, from the step).
        let change = [MOVE_SOUND, SOUND_CHANGE_FROM_SCREEN];
        for region in [0, REGION_LE_MANS] {
            let mut m = menus();
            m.campaign.region = region;
            m.campaign.player_team = 0x22;
            m.campaign.emails = vec![
                Email { class: 0, team: 0x31, ..Email::default() },
                Email { class: 1, team: 0x22, ..Email::default() },
            ];
            m.go_to(EMAIL_LIST);
            // On the list: ↑ at the top, ← and → do nothing; ↓ moves; Enter opens.
            for key in [Input::Top, Input::Left, Input::Right, Input::Low] {
                assert_eq!(sounds(&m.run_step(key)), [MOVE_SOUND], "region {region} {key:?}");
            }
            assert_eq!(sounds(&m.run_step(Input::Confirm)), change);
            assert_eq!(m.screen, EMAIL);
            // On the open e-mail: ↑/↓ do nothing, → changes button, ← goes back; Esc to the list.
            for key in [Input::Top, Input::Low, Input::Right, Input::Left] {
                assert_eq!(sounds(&m.run_step(key)), [MOVE_SOUND], "region {region} {key:?}");
            }
            assert_eq!(sounds(&m.run_step(Input::Return)), change);
            assert_eq!(m.screen, EMAIL_LIST);
            assert_eq!(sounds(&m.run_step(Input::Return)), change, "the list Esc");
        }
    }

    #[test]
    fn enter_and_esc_33_return_to_car_team_email() {
        let mut m = no_33(40);
        m.campaign.put_email(6, 0x10, &mut crate::attract_24h::CrtRand::default());
        m.campaign.put_email(6, 0x31, &mut crate::attract_24h::CrtRand::default());
        m.campaign.put_email(6, 0x2d, &mut crate::attract_24h::CrtRand::default());
        m.game.player_car = 0x2d;
        m.game.track_number = 4;
        let p = m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (EMAIL, TELEMETRY));
        assert_eq!(m.campaign.selected, 2);
        let sounds = |p: &[Request]| p.iter().filter(|x| **x == Request::Sound(ESCAPE_SOUND)).count();
        assert_eq!(sounds(&p), 1, "only the screen change sound");

        let mut m = no_33(40);
        m.campaign.put_email(6, 0x10, &mut crate::attract_24h::CrtRand::default());
        m.campaign.put_email(6, 0x31, &mut crate::attract_24h::CrtRand::default());
        m.game.player_car = 0x31;
        m.game.track_number = 7;
        let p = m.run_step(Input::Return);
        assert_eq!((m.screen, m.previous), (EMAIL_LIST, TELEMETRY));
        assert_eq!(m.campaign.selected, 1);
        assert_eq!(sounds(&p), 2, "the 0xb of Esc and that of the screen change");
        let mut m = no_33(40);
        m.campaign.put_email(6, 0x10, &mut crate::attract_24h::CrtRand::default());
        m.game.player_car = 0x63;
        m.game.track_number = 4;
        m.run_step(Input::Confirm);
        assert_eq!(m.campaign.selected, 0);
    }

    #[test]
    fn the_33_sum_speed_profile_one_lap_per_meta() {
        let d = telemetry_data(32);
        let x = d.abscissas();
        assert_eq!(&x[..4], &[1, 2, 60, 120]);
        assert_eq!(x[7], 298);
        assert_eq!(x[8], 301, "the finish line added one lap");
        assert_eq!(x[16], 601);
        assert_eq!(d.profile_total(&x), 600, "min(x[n − 5], 2 × lap)");
        let p = d.speed_profile();
        assert_eq!(p.total, 600);
        assert_eq!(p.segments.len(), 15, "the pieces with x[k+1] < 600");
        assert!(p.segments.iter().all(|s| s.x1 < p.total));
        assert_eq!(p.segments[0].v1, 41);
        assert_eq!(p.laps, vec![(301, 1)], "the finish line of the first lap");
        let v = TelemetryData::default().speed_profile();
        assert!(v.segments.is_empty() && v.laps.is_empty());
    }

    #[test]
    fn diagram_g_33_cuts_ends() {
        let a = |lat: i32, lon: i32| TelemetrySample {
            speed: 0,
            lateral: 0x80 + lat,
            longitudinal: 0x80 + lon,
            position: 0,
        };
        let d =
            TelemetryData::from_samples(100, &[a(16, -16), a(127, 0), a(-127, 0), a(-128, 128)]);
        let g = d.g_points();
        assert_eq!(g[0], (10, -10));
        assert_eq!(g[1], (79, 0), "127·5/8 = 79,4 → 79");
        assert_eq!(g[2], (-79, 0));
        assert_eq!(g[3], (0, 0), "−80 and +80 go to 0");
        assert_eq!(g.len(), TELEMETRY_SAMPLES);
        assert_eq!(g[100], (0, 0), "without a sample: (0 − 0x80) → −80 → 0");
    }

    #[test]
    fn g_outline_and_convex_wrapper() {
        let a = |lat: i32, lon: i32| TelemetrySample {
            speed: 0,
            lateral: 0x80 + lat,
            longitudinal: 0x80 + lon,
            position: 0,
        };
        let d = TelemetryData::from_samples(100, &[a(0, -16), a(16, 16), a(-16, 16), a(0, 0)]);
        let c = d.g_outline();
        assert_eq!(c, vec![(0, -10), (10, 10), (-10, 10)]);
        assert!(TelemetryData::default().g_outline().is_empty());
    }

    #[test]
    fn numbers_33_are_speed_x2_and_accelerations_minus_0x80() {
        let d = telemetry_data(20);
        assert_eq!(d.shown_speed(3), (40 + 3) * 2);
        assert_eq!(d.lateral_shown(0), -20);
        assert_eq!(d.shown_longitudinal(0), -24);
        assert_eq!(value_of(&d.speed, 9999), 0);
    }

    #[test]
    fn texts_33_has_6_languages() {
        assert_eq!(TelemetryText::Speed.at(0), "Speed");
        assert_eq!(TelemetryText::Speed.at(5), "Velocidade");
        assert_eq!(TelemetryText::MoveForwardBack.at(3), "Avanzar/Retrasar");
        assert_eq!(TelemetryText::Lap.at(2), "Runde");
        assert_eq!(TelemetryText::Next.at(9), "Seguinte", "clamped to 5 (PT)");
    }

    #[test]
    fn menus_sounds_match_with_measured_ids() {
        use lm24_data::frontend_flows::MENU_SOUNDS;
        for (id, file) in [
            (ESCAPE_SOUND, "tchoc03.wav"),
            (MOVE_SOUND, "lightclick02.wav"),
            (VALUE_SOUND, "gearclunk05.wav"),
            (RESULT_SOUND, "crowdcheer01.wav"),
        ] {
            let s = MENU_SOUNDS
                .iter()
                .find(|s| s.id == id)
                .expect("missing sound");
            assert_eq!(s.file, file, "id {id}");
            assert_eq!(
                frontend_flows::sprite_per_id(id, frontend_flows::ResourceKind::Wav)
                    .unwrap()
                    .name,
                file
            );
        }
    }

    #[test]
    fn flags_and_languages_has_measured_ids() {
        assert_eq!(LANGUAGES.len(), 6);
        assert_eq!(FLAGS.len(), 6);
        let measured = [0x90, 0x9c, 0xc0, 0xcc, 0xd8, 0xe4];
        for (i, off) in measured.iter().enumerate() {
            let s = frontend_flows::sprite_per_name(FLAGS[i]).unwrap();
            assert_eq!(
                s.id as usize,
                off / 0xc,
                "flag {i}"
            );
        }
        assert_eq!(FLAGS[0], "britain.f24");
        assert_eq!(FLAGS[5], "portugal.f24");
    }

    #[test]
    fn weather_icons_exist() {
        for name in WEATHER_ICONS {
            let s = frontend_flows::sprite_per_name(name).expect("missing weather icon");
            assert_eq!(s.kind, frontend_flows::ResourceKind::F24);
        }
    }


    #[test]
    fn list_navigation_brakes_in_tips_and_plays_measured_sounds() {
        let mut m = menus();
        assert_eq!(m.block().selected, 0);
        let p = m.run_step(Input::Top);
        assert_eq!(m.block().selected, 0);
        assert!(!p.contains(&Request::Sound(MOVE_SOUND)));
        let p = m.run_step(Input::Low);
        assert_eq!(m.block().selected, 1);
        assert_eq!(p, vec![Request::Sound(MOVE_SOUND)]);
        let p = m.run_step(Input::Top);
        assert_eq!(m.block().selected, 0);
        assert_eq!(p, vec![Request::Sound(MOVE_SOUND)]);
        for _ in 0..5 {
            m.run_step(Input::Low);
        }
        assert_eq!(m.block().selected, 5);
        assert!(m.run_step(Input::Low).is_empty());
        assert_eq!(m.block().selected, 5);
    }

    #[test]
    fn options_changes_language_in_flag_screen() {
        let mut m = menus();
        m.player_name = "DUKE".into();
        m.options.language = 0;
        let cards = m.campaign.emails.clone();
        m.go_to(OPTIONS);
        choose(&mut m, 4);
        assert_eq!((m.screen, m.previous, m.pending_language), (PLAYER_NAME, OPTIONS, 0));
        for _ in 0..7 {
            m.run_step(Input::Right);
        }
        assert_eq!((m.pending_language, m.options.language), (5, 0), "only Enter applies it");
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.options.language), (OPTIONS, 5));
        assert!(!m.writing_name);
        assert_eq!(m.player_name, "DUKE");
        assert_eq!(m.campaign.emails, cards);
        choose(&mut m, 4);
        assert_eq!(m.pending_language, 5);
        m.run_step(Input::Left);
        m.run_step(Input::Return);
        assert_eq!((m.screen, m.options.language), (OPTIONS, 5));
        assert_eq!(m.player_name, "DUKE");
    }

    #[test]
    fn escape_chooses_last_item() {
        let mut m = menus();
        m.go_to(OPTIONS);
        let p = m.run_step(Input::Return);
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!(m.screen, MAIN_MENU);
        m.go_to(OPTIONS);
        m.go_to(ARCADE);
        m.run_step(Input::Return);
        assert_eq!(m.screen, MAIN_MENU);
        m.run_step(Input::Return);
        assert!(m.box_.is_some());
    }

    #[test]
    fn main_menu_carries_to_5_screens_and_requests_output() {
        let mut m = menus();
        let p = choose(&mut m, 0); // Le Mans 24 Hours
        assert_eq!(m.screen, SELECT_MODE);
        assert!(p
            .iter()
            .any(|x| matches!(x, Request::ChangedFromScreen(SELECT_MODE))));
        m.go_to(MAIN_MENU);
        choose(&mut m, 1);
        assert_eq!(m.screen, ARCADE);
        m.go_to(MAIN_MENU);
        choose(&mut m, 2);
        assert_eq!(m.screen, CHAMPIONSHIP);
        m.go_to(MAIN_MENU);
        choose(&mut m, 3);
        assert_eq!(m.screen, DRIVER_HISTORY);
        m.go_to(MAIN_MENU);
        choose(&mut m, 4);
        assert_eq!(m.screen, OPTIONS);
        m.go_to(MAIN_MENU);
        choose(&mut m, 5);
        assert_eq!(m.screen, MAIN_MENU);
        assert!(m.box_.is_some());
        assert_eq!(m.game.state, Door::Menus);
    }

    #[test]
    fn output_requests_confirmation_and_second_window_depends_of_already_have_saved() {
        let mut m = menus();
        m.already_saved = true;
        go_and_confirms(&mut m, 5);
        m.run_step(Input::Left);
        let p = m.run_step(Input::Confirm);
        assert_eq!(m.game.state, Door::Exit);
        assert!(p.contains(&Request::Exit));
        assert!(m.box_.is_none());

        let mut m = menus();
        go_and_confirms(&mut m, 5);
        m.run_step(Input::Left);
        let _ = m.run_step(Input::Confirm);
        let c = m.box_.expect("the second window should be open");
        assert!(c.second);
        assert_eq!(c.action, BoxAction::SaveBeforeOfExit);
        assert!(
            c.affirmative,
            "the second window opens with 'Yes' still highlighted (the original does not reset it)"
        );
        assert_eq!(m.game.state, Door::Menus);
        let p = m.run_step(Input::Confirm);
        assert_eq!(m.screen, SAVE_GAME_LIST);
        assert_eq!(m.save_mode, Some(SaveMode::Save));
        assert!(p.contains(&Request::SaveMenu(SaveMode::Save)));

        let mut m = menus();
        go_and_confirms(&mut m, 5);
        m.run_step(Input::Confirm);
        assert!(m.box_.is_none());
        assert_eq!(m.game.state, Door::Menus);
    }

    #[test]
    fn output_box_follows_process_confirm_box() {
        let mut m = menus();
        go_and_confirms(&mut m, 5);
        assert!(!m.box_.unwrap().affirmative);
        m.run_step(Input::Left);
        assert!(m.box_.unwrap().affirmative);
        m.run_step(Input::Left);
        assert!(!m.box_.unwrap().affirmative, "the second arrow goes back to 'No'");
        m.run_step(Input::Right);
        assert!(m.box_.unwrap().affirmative);

        let mut m = menus();
        go_and_confirms(&mut m, 5);
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        m.run_step(Input::Right);
        let p = m.run_step(Input::Confirm);
        assert_eq!(m.game.state, Door::Exit);
        assert!(p.contains(&Request::Exit));
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
        assert_ne!(m.screen, SAVE_GAME_LIST);

        let mut m = menus();
        go_and_confirms(&mut m, 5);
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        let p = m.run_step(Input::Return);
        assert!(m.box_.is_none());
        assert_eq!(m.game.state, Door::Menus);
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
    }

    #[test]
    fn screen_6_reopens_box_with_last_highlight_and_0_restores() {
        let mut m = menus();
        m.go_to(MENU_ATRATIVO);
        let quit = MENU_ITEMS_ATRATIVO.len() - 1; // Quit Game
        choose(&mut m, quit);
        assert!(!m.box_.unwrap().affirmative);
        m.run_step(Input::Right);
        m.run_step(Input::Return);
        choose(&mut m, quit);
        assert!(
            m.box_.unwrap().affirmative,
            "FUN_10043200 does not reset DAT_101e2e1c"
        );
        m.run_step(Input::Return);
        m.go_to(MAIN_MENU);
        choose(&mut m, 5);
        assert!(!m.box_.unwrap().affirmative);
    }

    #[test]
    fn box_enters_slide_from_left_in_middle_second() {
        let (d, a) = box_slip_step(0.0, 33);
        assert!(d > 280 && d < 320, "{d}");
        let mut a = a;
        let mut n = 1;
        let mut d = d;
        while a < std::f32::consts::FRAC_PI_2 {
            (d, a) = box_slip_step(a, 33);
            n += 1;
        }
        assert_eq!(d, 0);
        assert!((15..=18).contains(&n), "{n} frames");
    }

    #[test]
    fn new_profile_arrives_to_42_with_two_offers() {
        let mut m = Menus::new();
        m.go_to(CHAMPIONSHIP);
        m.mut_block().selected = 1;
        let mut p = Vec::new();
        m.execute(Action::NewSeason(0), &mut p);
        assert_eq!(m.screen, EMAIL_LIST, "New Sprint opens the list, not the 1st e-mail");
        for r in 0..2 {
            let eq: Vec<u8> = m.campaign.careers[r]
                .emails
                .iter()
                .map(|e| e.team)
                .collect();
            assert_eq!(eq, vec![0x31, 0x2d], "career {r}");
            assert!(m.campaign.careers[r]
                .emails
                .iter()
                .all(|e| e.class == 6 && !e.read));
        }
    }

    #[test]
    fn new_with_empty_career_does_not_clear_box() {
        let mut m = Menus::new();
        m.campaign.careers[0].emails.push(Email {
            class: 4,
            ..Email::default()
        });
        let before = m.campaign.careers[0].emails.clone();
        m.go_to(CHAMPIONSHIP);
        m.execute(Action::NewSeason(0), &mut Vec::new());
        assert_eq!(m.campaign.careers[0].emails, before);
        assert_eq!(
            (
                m.campaign.careers[0].player_team,
                m.campaign.careers[0].round
            ),
            (0, 0)
        );
    }

    #[test]
    fn items_42_order_in_4_cases() {
        let r = |s, e| -> Vec<&'static str> {
            championship_items(s, e)
                .iter()
                .map(|i| match i.label {
                    Label::Fixed(t) => t,
                    _ => "?",
                })
                .collect()
        };
        assert_eq!(
            r(false, false),
            ["New Endurance", "New Sprint", "Main Menu"]
        );
        assert_eq!(
            r(true, false),
            [
                "New Endurance",
                "Continue Sprint",
                "New Sprint",
                "Main Menu"
            ]
        );
        assert_eq!(
            r(false, true),
            [
                "Continue Endurance",
                "New Sprint",
                "New Endurance",
                "Main Menu"
            ]
        );
        assert_eq!(
            r(true, true),
            [
                "Continue Endurance",
                "Continue Sprint",
                "New Endurance",
                "New Sprint",
                "Main Menu"
            ]
        );
    }

    #[test]
    fn selection_42_never_stays_outside_list() {
        let mut m = Menus::new();
        m.blocks[CHAMPIONSHIP as usize].selected = 4;
        m.go_to(CHAMPIONSHIP);
        assert_eq!(m.items().len(), 3);
        assert!(m.block().selected <= 2);
        m.blocks[CHAMPIONSHIP as usize].selected = 4;
        m.run_step(Input::Confirm);
        assert_eq!(
            m.screen, MAIN_MENU,
            "Enter runs the last item (Main Menu)"
        );
    }

    #[test]
    fn the_20_shows_five_items_of_each_time() {
        assert_eq!(SCREENS[20].visible, 5);
        let mut m = menus();
        m.saved_games = (0..8).map(|i| format!("J{i}")).collect();
        m.go_to(SAVE_GAME_NAME);
        m.execute(Action::OpenSave(SaveMode::Load), &mut Vec::new());
        assert_eq!(m.block().visible, 5);
    }

    #[test]
    fn the_20_without_mode_notice_games() {
        let mut m = menus();
        m.go_to(SAVE_GAME_NAME);
        m.execute(Action::OpenSave(SaveMode::Load), &mut Vec::new());
        assert_eq!(m.empty_list_notice(), Some("No Games To Load"));
        assert_eq!(m.replay_notice(), Some(("No Games To Load", 300.0)));
        m.save_mode = Some(SaveMode::Erase);
        assert_eq!(m.empty_list_notice(), Some("No Games To Delete"));
        m.save_mode = Some(SaveMode::Save);
        assert_eq!(m.empty_list_notice(), None, "Empty is there");
        m.save_mode = Some(SaveMode::Load);
        m.saved_games = vec!["DUKE".into()];
        assert_eq!(m.empty_list_notice(), None);
    }

    #[test]
    fn current_save_name_follows_load_and_save() {
        let mut m = menus();
        assert_eq!(m.current_save_name, "default");
        m.loaded("ABC", Some(Championship::default()));
        assert_eq!(m.current_save_name, "ABC");
        m.loaded("XYZ", None);
        assert_eq!(m.current_save_name, "ABC", "a failure does not change the name");
        m.saved("NOVO", true);
        assert_eq!(m.current_save_name, "NOVO");
        m.saved("OUTRO", false);
        assert_eq!(m.current_save_name, "NOVO");
    }

    #[test]
    fn the_20_reads_selection_header_and_rele_folder_each_input() {
        let mut m = menus();
        m.go_to(SAVE_GAME_NAME);
        let mut p = Vec::new();
        m.execute(Action::OpenSave(SaveMode::Load), &mut p);
        assert!(p.contains(&Request::ReadGames), "{p:?}");
        let p = m.set_games(vec!["A".into(), "B".into()]);
        assert_eq!(p, vec![Request::ReadGameHeader("A".into())]);
        m.set_header(Some("Save: x".into()));
        assert_eq!(m.save_header.as_deref(), Some("Save: x"));
        let p = m.run_step(Input::Low);
        assert!(p.contains(&Request::ReadGameHeader("B".into())), "{p:?}");
        m.set_header(None);
        assert_eq!(m.save_header, None);
    }

    #[test]
    fn screen_20_list_games_and_46_opens_in_right_mode() {
        let mut m = menus();
        m.saved_games = vec!["DUKE".into(), "OUTRO".into()];
        m.go_to(SAVE_GAME_NAME);
        m.execute(Action::OpenSave(SaveMode::Save), &mut Vec::new());
        assert_eq!(m.screen, SAVE_GAME_LIST);
        assert_eq!(m.previous, SAVE_GAME_NAME);
        let texts: Vec<String> = m.items().iter().map(|i| m.item_text(i)).collect();
        assert_eq!(texts, ["DUKE", "OUTRO", "Empty", "Back"]);
        m.save_mode = Some(SaveMode::Load);
        let texts: Vec<String> = m.items().iter().map(|i| m.item_text(i)).collect();
        assert_eq!(texts, ["DUKE", "OUTRO", "Back"]);
    }

    /// A new name on screen 20 is compared with the *Empty* of the current language
    /// (`DrawSaveGameMenu`): in French "Vide" already exists and "Empty" does not.
    #[test]
    fn screen_20_new_name_compares_with_translated_empty() {
        let mut m = menus();
        m.player_name = "VIDE".into();
        m.empty_in_language = "Vide".into();
        m.execute(Action::OpenSave(SaveMode::Save), &mut Vec::new());
        m.run_step(Input::Confirm);
        assert_eq!(m.save_name.as_deref(), Some("VIDE"));
        assert_eq!(m.written_char('^'), vec![Request::Message(10)]);
        for _ in 0..4 {
            m.written_char('#');
        }
        for c in "EMPTY".chars() {
            m.written_char(c);
        }
        assert_eq!(m.written_char('^'), vec![Request::SaveAs("EMPTY".into())]);
    }

    #[test]
    fn screen_20_saves_with_new_name_or_per_top() {
        let mut m = menus();
        m.player_name = "DUKE".into();
        m.saved_games = vec!["DUKE".into()];
        m.execute(Action::OpenSave(SaveMode::Save), &mut Vec::new());
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!(m.save_name.as_deref(), Some("DUKE"));
        assert_eq!(m.written_char('^'), vec![Request::Message(10)]);
        m.written_char('2');
        assert_eq!(
            m.written_char('^'),
            vec![Request::SaveAs("DUKE2".into())]
        );
        assert_eq!(m.save_name, None);
        let p = m.saved("DUKE2", true);
        assert!(p.contains(&Request::Message(1)));
        assert!(m.already_saved);
        assert_eq!(m.screen, SAVE_GAME_NAME);
        assert_eq!(
            m.saved_games,
            vec!["DUKE".to_string(), "DUKE2".to_string()]
        );
        m.message_step(3000);
        m.execute(Action::OpenSave(SaveMode::Save), &mut Vec::new());
        m.run_step(Input::Confirm);
        assert_eq!(m.box_.map(|c| c.action), Some(BoxAction::Overwrite));
        m.run_step(Input::Left);
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::SaveAs("DUKE".into())));
        assert!(m.save_per_top);
    }

    #[test]
    fn the_20_footer_empty_and_save_name_follow_ghidra() {
        let mut m = menus();
        m.go_to(SAVE_GAME_LIST);
        let r = m.footer();
        assert_eq!((r.left, r.right), (None, Some("Esc - Back")));
        m.options.language = 5;
        assert_eq!(m.footer().right, Some("Esc - Voltar"));

        let mut m = menus();
        m.player_name = "DUKE".into();
        m.saved_games = vec!["A".into()];
        m.execute(Action::OpenSave(SaveMode::Save), &mut Vec::new());
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        for _ in 0..4 {
            m.written_char('#');
        }
        for c in "empty".chars() {
            m.written_char(c);
        }
        assert_eq!(m.written_char('^'), vec![Request::Message(10)]);
        assert!(m.save_name.is_some(), "the name stays open");

        let mut m = menus();
        m.save_per_top = true;
        m.saved("A", true);
        assert_eq!(m.current_save_name, "default");
        m.save_per_top = false;
        m.saved("B", true);
        assert_eq!(m.current_save_name, "B");
        m.save_per_top = true;
        m.saved("C", true);
        assert_eq!(m.current_save_name, "C");
    }

    fn replays(mode: ReplayMode, files: &[&str], has_to_keep: bool) -> Menus {
        let mut m = menus();
        m.go_to(CHAMPIONSHIP_SEASON);
        let p = m.open_replays(mode, CHAMPIONSHIP_SEASON);
        assert!(p.contains(&Request::ReadReplays(mode)));
        let f: Vec<String> = files.iter().map(|s| s.to_string()).collect();
        m.set_replays(&f, has_to_keep, "Empty");
        m
    }

    fn item_texts(m: &Menus) -> Vec<String> {
        m.items().iter().map(|i| m.item_text(i)).collect()
    }

    #[test]
    fn screen_22_list_replays_and_requests_that_enter_chooses() {
        let mut m = replays(ReplayMode::Lap, &["Monza.lap", "Sebring.lap"], false);
        assert_eq!(m.screen, REPLAYS);
        assert_eq!(item_texts(&m), ["Monza", "Sebring", "Back"]);
        assert_eq!((m.description().style, m.block().visible), (2, 5));
        assert_eq!(m.replay_title(), "View Lap Replay");
        assert_eq!(m.replay_notice(), None);
        assert!(!m.replays_without_list());
        let r = m.footer();
        assert_eq!((r.left, r.right), (None, Some("Enter - Select")));
        m.run_step(Input::Low);
        m.run_step(Input::Low);
        m.run_step(Input::Low);
        assert_eq!(m.block().selected, 2, "stops at Back");
        m.run_step(Input::Top);
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::SeeReplay {
            race: false,
            file: "Sebring.lap".into()
        }));
        assert_eq!(m.screen, REPLAYS, "playback is not implemented: it does not leave");
        let p = m.run_step(Input::Return);
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        let mut m = replays(ReplayMode::Race, &["A.b.rac"], false);
        assert_eq!(item_texts(&m), ["A", "Back"], "cuts at the first dot");
        assert_eq!(m.replay_title(), "View Race Replay");
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::SeeReplay {
            race: true,
            file: "A.rac".into()
        }));
        let many: Vec<String> = (0..40).map(|i| format!("r{i}.rac")).collect();
        let mut m = menus();
        m.open_replays(ReplayMode::Race, MAIN_MENU);
        m.set_replays(&many, false, "Empty");
        assert_eq!(m.items().len(), REPLAY_MAXIMUM + 1);
    }

    #[test]
    fn screen_22_without_replays_shows_notice_and_only_has_back() {
        let mut m = replays(ReplayMode::Lap, &[], false);
        assert_eq!(item_texts(&m), ["Back"]);
        assert_eq!(
            m.replay_notice(),
            Some(("No Lap Replays to View", 180.0))
        );
        m.replay_mode = ReplayMode::Race;
        assert_eq!(
            m.replay_notice(),
            Some(("No Race Replays To View", 180.0))
        );
        let p = m.run_step(Input::Confirm);
        assert!(!p.iter().any(|q| matches!(q, Request::SeeReplay { .. })));
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
    }

    #[test]
    fn screen_22_guard_replay_with_chosen_name() {
        let mut m = replays(ReplayMode::Keep, &["Monza.rac"], true);
        assert_eq!(item_texts(&m), ["Monza", "Empty", "Back"]);
        assert_eq!(m.replay_title(), "Save Replay");
        assert_eq!(m.replay_notice(), None);
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!(
            m.save_name.as_deref(),
            Some("Empty"),
            "starts with the entry"
        );
        for _ in 0..5 {
            m.written_char('#');
        }
        for c in "abcdefghijklmnopq~".chars() {
            m.written_char(c);
        }
        assert_eq!(m.save_name.as_deref(), Some("abcdefghijklmno"), "up to 15");
        m.run_step(Input::Top);
        assert_eq!(m.block().selected, 0);
        assert_eq!(m.save_name.as_deref(), Some("abcdefghijklmno"));
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::KeepReplay {
            name: "abcdefghijklmno".into(),
            replace: None
        }));
        assert_eq!(m.save_name, None);
        let p = m.kept_replay(true);
        assert!(p.contains(&Request::Message(7)));
        assert_eq!(m.message, Some(7));
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        let mut m = replays(ReplayMode::Keep, &["Monza.rac"], true);
        m.run_step(Input::Confirm);
        assert_eq!(m.save_name.as_deref(), Some("Monza"));
        m.written_char('#');
        m.written_char('A');
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::KeepReplay {
            name: "MonzA".into(),
            replace: Some("Monza".into())
        }));
        let p = m.kept_replay(false);
        assert!(p.contains(&Request::Message(8)));
        let mut m = replays(ReplayMode::Keep, &[], true);
        m.run_step(Input::Confirm);
        for _ in 0..5 {
            m.written_char('#');
        }
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::KeepReplay {
            name: String::new(),
            replace: None
        }));
    }

    #[test]
    fn screen_22_esc_with_open_name_exits_and_guard_and_without_replay_only_warns() {
        let mut m = replays(ReplayMode::Keep, &[], true);
        m.run_step(Input::Confirm);
        let p = m.run_step(Input::Return);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        assert!(p.contains(&Request::KeepReplay {
            name: "Empty".into(),
            replace: Some("Empty".into())
        }));
        let p = m.kept_replay(true);
        assert!(p.contains(&Request::Message(7)));
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        let mut m = replays(ReplayMode::Keep, &[], true);
        let p = m.run_step(Input::Return);
        assert!(!p.iter().any(|q| matches!(q, Request::KeepReplay { .. })));
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        let mut m = replays(ReplayMode::Keep, &["X.rac"], false);
        assert!(m.replays_without_list());
        assert_eq!(
            m.replay_notice(),
            Some(("No Race Replays to Save", 240.0))
        );
        let p = m.run_step(Input::Confirm);
        assert!(!p.iter().any(|q| matches!(q, Request::KeepReplay { .. })));
        assert_eq!((m.screen, m.save_name.clone()), (CHAMPIONSHIP_SEASON, None));
    }

    #[test]
    fn mode_22_persists_and_names_cut() {
        let mut m = menus();
        assert_eq!(m.replay_mode, ReplayMode::Lap);
        m.open_replays(ReplayMode::Keep, CHAMPIONSHIP_SEASON);
        m.go_to(CHAMPIONSHIP_SEASON);
        m.go_to(REPLAYS);
        assert_eq!(m.replay_mode, ReplayMode::Keep);
        assert_eq!(replay_name("a.b.rac"), "a");
        assert_eq!(replay_name(&"x".repeat(40)).len(), 29);
    }

    #[test]
    fn the_13_count_per_read_one_only_time_input() {
        let mut m = menus();
        m.campaign.emails.clear();
        m.campaign.emails.push(Default::default());
        m.campaign.emails.push(Default::default());
        m.go_to(CHAMPIONSHIP_SEASON);
        assert_eq!(m.by_read_from_13, 2);
        assert_eq!(m.block().selected, 1);
        m.campaign.emails[0].read = true;
        assert_eq!(m.by_read_from_13, 2);
        m.go_to(CHAMPIONSHIP_SEASON);
        assert_eq!(m.by_read_from_13, 1);
        m.campaign.emails[1].read = true;
        m.go_to(CHAMPIONSHIP_SEASON);
        assert_eq!(m.by_read_from_13, 0);
    }

    #[test]
    fn the_13_plays_0xc_to_move_and_0xb_to_esc() {
        let mut m = menus();
        m.go_to(CHAMPIONSHIP_SEASON);
        let p = m.run_step(Input::Low);
        assert_eq!(p, vec![Request::Sound(0xc)]);
        let p = m.run_step(Input::Return);
        assert!(p.contains(&Request::Sound(0xb)));
    }

    #[test]
    fn item_0_13_reads_active_career_round() {
        let mut m = menus();
        m.campaign.careers[0].round = 5;
        m.campaign.careers[1].round = 0;
        m.campaign.region = 1;
        m.go_to(CHAMPIONSHIP_SEASON);
        assert_eq!(m.item_text(&m.items()[0]), "New Season");
        m.campaign.region = 0;
        assert_eq!(m.item_text(&m.items()[0]), "Race");
    }

    #[test]
    fn the_13_shows_five_items_and_never_save_replay() {
        let mut m = menus();
        m.go_to(CHAMPIONSHIP_SEASON);
        let items = m.items();
        assert_eq!(items.len(), 5);
        assert!(items.iter().all(|i| m.item_text(i) != "Save Replay"));
    }

    #[test]
    fn screen_13_has_original_5_options() {
        let mut m = menus();
        m.campaign.emails.clear();
        m.go_to(CHAMPIONSHIP_SEASON);
        let labels: Vec<Label> = m.items().iter().map(|i| i.label).collect();
        assert_eq!(
            labels,
            [
                "New Season",
                "View E-mails",
                "View Results Table",
                "Save Game",
                "Main Menu"
            ]
            .map(Label::Fixed)
        );
        assert_eq!(m.block().selected, 0, "without unread e-mails it stays on the first");
        let mut p = Vec::new();
        m.execute(m.items()[3].action, &mut p);
        assert_eq!(
            (m.screen, m.previous, m.save_mode),
            (
                SAVE_GAME_LIST,
                CHAMPIONSHIP_SEASON,
                Some(SaveMode::Save)
            )
        );
        m.campaign.round = 1;
        m.campaign.emails.push(Email::default());
        m.go_to(CHAMPIONSHIP_SEASON);
        assert_eq!(m.items()[0].label, Label::Fixed("Race"));
        assert_eq!(m.block().selected, 1);
    }

    #[test]
    fn screen_0_and_rebuilt_to_return_from_13_or_from_20() {
        let mut m = menus();
        for _ in 0..3 {
            m.run_step(Input::Low);
        }
        assert_eq!(m.block().selected, 3);
        m.go_to(OPTIONS);
        m.go_to(MAIN_MENU);
        assert_eq!(m.block().selected, 3);
        m.go_to(CHAMPIONSHIP_SEASON);
        m.go_to(MAIN_MENU);
        assert_eq!(m.block().selected, 0);
        for _ in 0..2 {
            m.run_step(Input::Low);
        }
        m.go_to(SAVE_GAME_LIST);
        m.go_to(MAIN_MENU);
        assert_eq!(m.block().selected, 0);
    }

    #[test]
    fn race_duration_turns_laps_and_cycles() {
        use super::RaceDuration::{Minutes, WithoutLimit};
        assert_eq!(WithoutLimit.laps(80.0), i32::MAX);
        assert_eq!(Minutes(12).laps(80.0), 9, "12 min / 80 s = 9 laps");
        assert_eq!(
            Minutes(1440).laps(80.0),
            1080,
            "24 h / 80 s = 1080 laps"
        );
        assert_eq!(Minutes(12).label(), "12 min");
        assert_eq!(Minutes(1440).label(), "24 h");
        assert_eq!(WithoutLimit.next(), Minutes(12));
        assert_eq!(Minutes(12).next(), Minutes(1440));
        assert_eq!(Minutes(1440).next(), WithoutLimit);
    }

    #[test]
    fn path_complete_arcade_opens_race_door() {
        let mut m = menus();
        m.tracks = vec![2, 3, 7];
        m.models = vec![12, 31, 45];
        m.model_index = 0;
        m.game.player_car = 12;
        // 0 → 41 (Arcade) → Practice.
        go_and_confirms(&mut m, 1);
        assert_eq!(m.screen, ARCADE);
        go_and_confirms(&mut m, 2);
        assert_eq!(m.screen, SELECT_CAR);
        let p = m.run_step(Input::Right);
        assert_eq!(m.shown_car(), 31);
        assert_eq!(m.game.player_car, 12);
        assert!(p.contains(&Request::Video("31.avi".to_string())));
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SELECT_CAR);
        assert_eq!(m.page(), 1);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SELECT_TRACK);
        assert_eq!(m.game.player_car, 31);
        m.run_step(Input::Right);
        for _ in 0..40 {
            m.advance_track(1.0 / 60.0);
        }
        assert_eq!(m.game.track_number, 3);
        m.run_step(Input::Low);
        m.run_step(Input::Right);
        assert_eq!(m.game.weather, 1);
        m.run_step(Input::Low);
        m.run_step(Input::Right);
        assert_eq!(m.game.fields.e58, 3);
        assert_eq!(m.game.day_hour, 3 * 0x5460);
        m.run_step(Input::Low);
        m.run_step(Input::Right);
        assert_eq!(m.current_pits(), Pits::Amateur);
        assert_eq!((m.game.players, m.game.mode_le_mans), (1, 0));
        m.run_step(Input::Top);
        m.run_step(Input::Top);
        m.run_step(Input::Top);
        assert_eq!(m.block().selected, 0);
        let p = m.run_step(Input::Confirm);
        assert_eq!(m.game.state, Door::Race);
        assert!(p.contains(&Request::OpenRace));
        assert_eq!(m.game.session_kind, 0);
        assert_eq!(m.game.grid.car_number, 1);
        assert_eq!(m.game.grid.cars[0], 31, "the chosen car");
        assert_eq!(m.game.grid.start_order[0], 31);
        assert_eq!(m.game.fields.e44, 1);
        assert_eq!(m.game.fields.e58, m.hour_index, "the Time line stays in +0x20e58");
        assert_eq!(m.game.fields.c78, 0);
        let (weather, hour, track) = (m.game.weather, m.hour_index, m.game.track_number);
        let possible: Vec<u32> = (0..6)
            .map(|r| practice_sky_index(weather, hour, track, || r))
            .collect();
        assert!(possible.contains(&m.game.fields.c44), "{} outside {possible:?}", m.game.fields.c44);
        assert_eq!(m.game.factors, [0.5; 4]);
        assert_eq!(m.game.one_player, OnePlayer::default());
        assert_eq!(m.game.players, 1, "the pits write +0x20c74");
        assert_eq!(m.game.day_hour, RACE_HOUR_IN_SCREEN_18, "14:00");
        assert_eq!(m.game.hour_and_minutes(), (14, 0));
    }

    #[test]
    fn with_one_player_only_door_writes_three_fields() {
        let mut m = menus();
        m.go_to(SELECT_TRACK);
        m.run_step(Input::Confirm);
        assert_eq!(m.game.state, Door::Race);
        assert_eq!(m.game.players, 0);
        assert_eq!(
            m.game.one_player,
            OnePlayer {
                e78: 1,
                e6c: 1,
                e68: 0.5
            }
        );
    }

    #[test]
    fn screen_18_turns_track_brakes_in_tips_and_follows_hour_rules() {
        let mut m = menus();
        m.tracks = AVAILABLE_TRACKS_IN_START.to_vec();
        m.game.track_number = 2;
        m.go_to(SELECT_TRACK);
        assert_eq!(m.track_animation, TrackAnimation::default());
        m.run_step(Input::Left);
        assert_eq!(m.track_animation.direction, 0);
        m.run_step(Input::Right);
        assert_eq!(m.track_animation.direction, 1);
        m.run_step(Input::Low);
        assert_eq!(
            m.block().selected,
            0,
            "the keys stop during the turn"
        );
        let mut swapped_in = None;
        for f in 1..=60 {
            m.advance_track(1.0 / 60.0);
            if swapped_in.is_none() && m.game.track_number == 3 {
                swapped_in = Some(f);
                let f = m.track_animation.name_force;
                assert!((120..=145).contains(&f), "the name at half strength: {f}");
            }
        }
        assert!(
            matches!(swapped_in, Some(14..=16)),
            "changes halfway (≈0.25 s): {swapped_in:?}"
        );
        assert_eq!(m.track_animation.direction, 0, "finished in 0.5 s");
        assert_eq!(m.track_animation.name_force, 0xfa);
        assert!(
            m.track_animation.mask > 0,
            "the masks are still moving out (127.5/s ≈ 2 s)"
        );
        for _ in 0..90 {
            m.advance_track(1.0 / 60.0);
        }
        assert_eq!(
            m.track_animation.mask, 0,
            "the entry masks finished"
        );
        m.game.track_number = 6;
        m.go_to(SELECT_TRACK);
        assert_eq!((m.game.fields.e58, m.game.day_hour), (0, 0));
        assert_eq!(weather_icon(0, 6, 0xa8c0), NIGHT_ICON);
        m.game.track_number = 8;
        m.go_to(SELECT_TRACK);
        assert_eq!((m.game.fields.e58, m.game.day_hour), (2, 0xa8c0));
        assert_eq!(weather_icon(0, 8, 0xa8c0), "sun.f24");
        m.game.track_number = 2;
        m.go_to(SELECT_TRACK);
        m.mut_block().selected = 1;
        for _ in 0..6 {
            m.run_step(Input::Right);
        }
        assert_eq!(m.game.weather, 3, "stops at the storm");
        assert_eq!(weather_icon(m.game.weather, 2, 0), "storm.f24");
        m.run_step(Input::Left);
        m.mut_block().selected = 2;
        m.run_step(Input::Left);
        assert_eq!((m.game.fields.e58, m.game.day_hour), (0, 0));
        let items = m.items();
        assert_eq!(m.item_text(&items[2]), "Time - Midnight");
        assert_eq!(m.item_text(&items[3]), "Pits Off");
        assert_eq!(m.item_text(&items[4]), "Back");
        assert_eq!(track_name(6), "Antares (Night)");
    }

    #[test]
    fn screen_27_coming_from_16_has_8_lines_brakes_and_lap_to_16() {
        let mut m = Menus::default();
        m.campaign.open_le_mans(&mut crate::attract_24h::CrtRand::default());
        m.go_to(LE_MANS_TRACK);
        m.mut_block().selected = 3;
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (CAR_SETUP_ADJUSTMENT, LE_MANS_TRACK));
        assert_eq!(m.car_setup_27_lines(), 8);
        assert_eq!(m.car_setup_line, 0);
        for _ in 0..5 {
            m.run_step(Input::Right);
        }
        assert_eq!(
            m.game.adjustments.tires,
            Tires::Rain,
            "the tyres stop at Wets"
        );
        m.run_step(Input::Low);
        m.game.adjustments.fuel = 0.5; // the default (1.0) is already at the top
        let c0 = m.game.adjustments.fuel;
        m.step_with_keys(Input::Nothing, false, true);
        assert!((m.game.adjustments.fuel - (c0 + 0.01)).abs() < 1e-4);
        for _ in 0..200 {
            m.step_with_keys(Input::Nothing, true, false);
        }
        assert!((m.game.adjustments.fuel - 0.1).abs() < 1e-4);
        for _ in 0..10 {
            m.run_step(Input::Low);
        }
        assert_eq!(m.car_setup_line, 7, "↓ stops at the last");
        m.run_step(Input::Right);
        assert_eq!(m.game.adjustments.speedometer, Speedometer::Mph);
        m.run_step(Input::Return);
        assert_eq!(m.screen, LE_MANS_TRACK);
    }

    #[test]
    fn screen_27_in_sprint_has_4_lines() {
        let mut m = Menus::default();
        m.campaign.region = 0;
        m.go_to(NEXT_RACE);
        m.go_to(CAR_SETUP_ADJUSTMENT);
        m.previous = NEXT_RACE;
        assert_eq!(m.car_setup_27_lines(), 4);
        m.run_step(Input::Low);
        m.run_step(Input::Right);
        assert_eq!(
            m.game.adjustments.speedometer,
            Speedometer::Mph,
            "line 1 of the 4-line form = speedometer"
        );
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (NEXT_RACE, CHAMPIONSHIP_SEASON));
    }

    /// `FUN_1004c390`/`FUN_1004bf50`: 27 opens on line 0; after 27 the *Back* of 40 returns to 13,
    /// as before going there.
    #[test]
    fn screen_27_opens_on_line_0_and_40_returns_to_13() {
        let mut m = Menus::default();
        m.campaign.region = 1;
        m.go_to(CHAMPIONSHIP_SEASON);
        m.go_to(NEXT_RACE);
        m.car_setup_line = 3;
        m.go_to(CAR_SETUP_ADJUSTMENT);
        assert_eq!(m.car_setup_line, 0);
        m.previous = NEXT_RACE;
        m.run_step(Input::Return);
        assert_eq!((m.screen, m.previous), (NEXT_RACE, CHAMPIONSHIP_SEASON));
        m.blocks[NEXT_RACE as usize].selected = 3;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON, "the Back of 40");
    }

    #[test]
    fn screen_18_plays_0xe_only_when_the_value_changes_and_enter_is_silent() {
        let mut m = menus();
        m.go_to(SELECT_TRACK);
        m.mut_block().selected = 1;
        m.game.weather = 0;
        assert!(m.run_step(Input::Left).is_empty(), "stops at 0: no sound");
        assert_eq!(m.run_step(Input::Right), vec![Request::Sound(VALUE_SOUND)]);
        // Enter on a line with no action: the original's sound 0 is silent.
        assert!(m.run_step(Input::Confirm).is_empty());
        m.mut_block().selected = 3;
        assert!(m.run_step(Input::Left).is_empty(), "pits already Off");
        assert_eq!(m.run_step(Input::Right), vec![Request::Sound(VALUE_SOUND)]);
    }

    #[test]
    fn screen_18_opens_car_setup_27_only_with_pits_on() {
        let mut m = menus();
        m.go_to(SELECT_TRACK);
        for _ in 0..3 {
            m.run_step(Input::Low);
        }
        assert_eq!(m.block().selected, 3);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SELECT_TRACK);
        // Com pits → o Car Setup 27.
        m.run_step(Input::Right);
        assert_eq!(m.current_pits(), Pits::Amateur);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CAR_SETUP_ADJUSTMENT);
        m.go_to(SELECT_TRACK);
        m.mut_block().selected = 4;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SELECT_CAR);
    }

    #[test]
    fn card_swap_markers_is_part_lines_how_original() {
        let model = "# want ^ for the % seat and this sentence is long enough to wrap twice over the limit.";
        let l = card_body(model, "Team Marcos", "DUKE", 0x31);
        let junto: String = l.concat();
        assert!(junto.starts_with("Team Marcos want DUKE for the GT2 seat"));
        assert!(l.len() >= 2);
        for (i, line) in l.iter().enumerate() {
            assert!(
                line.chars().count() <= CARD_COLUMNS,
                "line {i} too long: {line:?}"
            );
            assert_eq!(line.starts_with(' '), i > 0, "line {i}: {line:?}");
        }
        assert_eq!(junto, "Team Marcos want DUKE for the GT2 seat and this sentence is long enough to wrap twice over the limit.");
        assert_eq!(
            card_body("% %", "", "", 0x40),
            vec!["Prototype Prototype"]
        );
        let mut m = Menus::default();
        m.campaign.new_season(0, &mut m.game.attract_prng);
        assert!(m
            .campaign
            .emails
            .iter()
            .all(|e| e.model.is_some_and(|k| k < OFFER_CARDS) && e.body.is_empty()));
    }

    #[test]
    fn input_lap_box_escape_to_42_same_after_of_open_one_email() {
        let mut m = menus();
        m.go_to(CHAMPIONSHIP);
        m.go_to(EMAIL_LIST);
        m.campaign.new_season(0, &mut m.game.attract_prng);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL);
        m.run_step(Input::Return);
        assert_eq!(m.screen, EMAIL_LIST);
        m.run_step(Input::Return);
        assert_eq!(m.screen, CHAMPIONSHIP);
    }

    #[test]
    fn extra_offer_classes_has_three_buttons() {
        for class in 10u8..=15 {
            let r: Vec<&str> = email_options(class)
                .iter()
                .map(|i| match i.label {
                    Label::Fixed(s) => s,
                    _ => "?",
                })
                .collect();
            assert_eq!(
                r,
                vec!["Sign for Team", "View Car", "Back"],
                "class {class}"
            );
        }
    }

    #[test]
    fn sign_with_team_does_not_move_in_stage_and_promises_class_0_team() {
        let mut m = menus();
        m.campaign.region = 0;
        m.campaign.player_team = 0x31;
        m.campaign.stage = 0;
        m.campaign.emails = vec![Email {
            class: 0,
            team: 0x41,
            ..Email::default()
        }];
        m.campaign.selected = 0;
        let before = m.campaign.standings.clone();
        assert!(
            !m.campaign.sign_team(&mut crate::attract_24h::CrtRand::default()),
            "does not draw the grid"
        );
        assert_eq!(m.campaign.stage, 0);
        assert_eq!(m.campaign.standings, before);
        assert_eq!(m.campaign.player_team, 0x31);
        assert_eq!(m.campaign.career().promised_team, Some(0x41));
    }

    #[test]
    fn class_8_continue_with_promised_team_opens_box() {
        let mut m = menus();
        m.campaign.region = 0;
        m.campaign.player_team = 0x31;
        m.campaign.emails = vec![Email {
            class: 8,
            team: 0x41,
            ..Email::default()
        }];
        m.campaign.selected = 0;
        m.campaign.mut_career().promised_team = Some(0x41);
        m.campaign.round = 3;
        m.go_to(EMAIL);
        m.mut_block().selected = 0;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL);
        assert_eq!(m.box_.map(|c| c.action), Some(BoxAction::SkipSeason));
        m.run_step(Input::Return);
        assert!(m.box_.is_some());
        m.box_ = None;
        m.campaign.mut_career().promised_team = None;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
    }

    #[test]
    fn skip_to_next_season_sim_assumes_team_and_zeros_round() {
        let open = || {
            let mut m = menus();
            m.campaign.region = 0;
            m.campaign.player_team = 0x31;
            m.campaign.emails = vec![Email {
                class: 8,
                team: 0x41,
                ..Email::default()
            }];
            m.campaign.selected = 0;
            m.campaign.mut_career().promised_team = Some(0x41);
            m.campaign.round = 3;
            m.go_to(EMAIL);
            m.mut_block().selected = 0;
            m.run_step(Input::Confirm);
            m
        };
        let mut m = open();
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        // The *End of Season* before 13; Esc cuts it (the sound is the screen change one).
        assert_eq!(m.screen, EMAIL);
        assert!(m.end_of_season_notice.is_some());
        m.run_step(Input::Return);
        assert_eq!(m.end_of_season_notice, None);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        assert!(m.box_.is_none());
        assert_eq!(m.campaign.player_team, 0x41);
        assert_eq!(m.campaign.career().promised_team, None);
        assert_eq!(m.campaign.round, 0);
        assert_eq!(m.campaign.stage, 1);
        let mut n = open();
        n.run_step(Input::Confirm);
        assert_eq!(n.screen, CHAMPIONSHIP_SEASON);
        assert_eq!(n.campaign.player_team, 0x31);
        assert_eq!(n.campaign.round, 3);
    }

    #[test]
    fn single_button_does_not_change_with_arrows() {
        assert_eq!(email_options(4).len(), 1);
        let mut m = menus();
        m.campaign.region = 0;
        m.campaign.emails = vec![Email {
            class: 4,
            ..Email::default()
        }];
        m.campaign.selected = 0;
        m.go_to(EMAIL);
        m.mut_block().selected = 0;
        for e in [
            Input::Left,
            Input::Right,
            Input::Top,
            Input::Low,
        ] {
            m.run_step(e);
            assert_eq!(m.block().selected, 0);
        }
        m.run_step(Input::Return);
        assert_eq!(m.screen, EMAIL_LIST);
    }

    #[test]
    fn escape_12_does_not_move_in_previous() {
        for (region, origin) in [(0u8, CHAMPIONSHIP_SEASON), (REGION_LE_MANS, 28)] {
            let mut m = menus();
            m.campaign.region = region;
            m.campaign.player_team = 5;
            m.campaign.emails = vec![Email {
                class: 4,
                ..Email::default()
            }];
            m.go_to(origin);
            m.go_to(EMAIL_LIST);
            m.run_step(Input::Confirm);
            assert_eq!(m.screen, EMAIL);
            m.run_step(Input::Return);
            assert_eq!(m.screen, EMAIL_LIST);
            m.run_step(Input::Return);
            assert_eq!(m.screen, origin, "region {region}");
        }
    }

    #[test]
    fn list_instruction_has_final_point() {
        let t = SCREENS[9].texts;
        assert!(t.contains(&"Press Enter to read highlighted message."));
        assert!(!t.contains(&"Press Enter to read highlighted message"));
    }

    #[test]
    fn email_label_and_from_line() {
        let mut m = menus();
        m.campaign.new_season(0, &mut m.game.attract_prng);
        m.campaign.emails = vec![
            Email {
                subject: "A".into(),
                ..Email::default()
            },
            Email {
                subject: "B".into(),
                ..Email::default()
            },
        ];
        m.campaign.selected = 1;
        m.go_to(EMAIL_LIST);
        let items = m.items();
        assert_eq!(m.item_text(&items[0]), "A");
        assert_eq!(m.item_text(&items[1]), "B");
    }

    #[test]
    fn open_one_email_read_mark_one_time() {
        let mut m = menus();
        m.campaign.new_season(0, &mut m.game.attract_prng);
        m.campaign.emails = vec![Email::default(), Email::default()];
        m.go_to(EMAIL_LIST);
        m.mut_block().selected = 0;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL);
        assert!(m.campaign.emails[0].read && !m.campaign.emails[1].read);
        let mut m2 = menus();
        m2.campaign.emails = vec![Email::default(), Email::default()];
        m2.go_to(EMAIL_LIST);
        let mut p = Vec::new();
        m2.execute(Action::ChooseEmail(0), &mut p);
        assert_eq!(m2.screen, EMAIL);
        assert!(m2.campaign.emails[0].read && !m2.campaign.emails[1].read);
    }

    #[test]
    fn list_escape_goes_13_34_or_42() {
        for (team, round, expected) in [
            (5u8, 0u8, CHAMPIONSHIP_SEASON),
            (0, 3, 0x22),
            (0, 0, CHAMPIONSHIP),
        ] {
            let mut m = menus();
            m.campaign.region = 0;
            m.campaign.player_team = team as _;
            m.campaign.round = round as _;
            m.go_to(EMAIL_LIST);
            m.run_step(Input::Return);
            assert_eq!(m.screen, expected, "team {team} round {round}");
        }
    }

    #[test]
    fn the_42_only_shows_championship_continue_with_team() {
        let labels = |m: &Menus| {
            m.items()
                .iter()
                .map(|i| m.item_text(i))
                .collect::<Vec<_>>()
        };
        let mut m = menus();
        m.go_to(CHAMPIONSHIP);
        assert_eq!(labels(&m), ["New Endurance", "New Sprint", "Main Menu"]);
        go_and_confirms(&mut m, 1);
        m.go_to(CHAMPIONSHIP);
        assert_eq!(labels(&m), ["New Endurance", "New Sprint", "Main Menu"]);
        m.campaign.player_team = 0x31;
        assert_eq!(
            labels(&m),
            [
                "New Endurance",
                "Continue Sprint",
                "New Sprint",
                "Main Menu"
            ]
        );
        m.mut_block().selected = 1;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        m.campaign.careers[0].player_team = 0;
        m.campaign.careers[1].player_team = 0x31;
        m.go_to(CHAMPIONSHIP);
        assert_eq!(
            labels(&m),
            [
                "Continue Endurance",
                "New Sprint",
                "New Endurance",
                "Main Menu"
            ]
        );
    }

    fn sign_and_lap_to_42(m: &mut Menus) {
        m.campaign.selected = 0;
        m.campaign.sign_team(&mut crate::attract_24h::CrtRand::default());
        m.campaign.round = 2;
        m.go_to(CHAMPIONSHIP);
    }

    #[test]
    fn two_careers_live_to_same_time() {
        let labels = |m: &Menus| {
            m.items()
                .iter()
                .map(|i| m.item_text(i))
                .collect::<Vec<_>>()
        };
        let mut m = menus();
        m.go_to(CHAMPIONSHIP);
        m.mut_block().selected = 0;
        go_and_confirms(&mut m, 1); // New Sprint
        assert_eq!(m.campaign.region, 0);
        sign_and_lap_to_42(&mut m);
        let sprint = m.campaign.careers[0].clone();
        assert_eq!(sprint.player_team, 0x31);
        assert_eq!(
            labels(&m),
            [
                "New Endurance",
                "Continue Sprint",
                "New Sprint",
                "Main Menu"
            ]
        );
        m.mut_block().selected = 0;
        go_and_confirms(&mut m, 0); // New Endurance
        assert_eq!(m.campaign.region, 1);
        assert_eq!(
            m.campaign.careers[0], sprint,
            "New Endurance does not touch Sprint"
        );
        sign_and_lap_to_42(&mut m);
        m.campaign.emails[0].subject = "Endurance".into();
        assert_eq!(
            labels(&m),
            [
                "Continue Endurance",
                "Continue Sprint",
                "New Endurance",
                "New Sprint",
                "Main Menu"
            ]
        );
        assert_eq!(m.campaign.careers[0].player_team, 0x31);
        assert_eq!(m.campaign.careers[0].round, 2);
        assert_eq!(
            m.campaign.summary(),
            "championship: sprint team 49 round 2 | endurance team 49 round 2 | active 1"
        );
        m.mut_block().selected = 0;
        go_and_confirms(&mut m, 1);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        assert_eq!(m.campaign.region, 0);
        assert_eq!(m.campaign.emails, sprint.emails);
        // Continue Endurance → a 1.
        m.go_to(CHAMPIONSHIP);
        m.mut_block().selected = 0;
        go_and_confirms(&mut m, 0);
        assert_eq!(m.campaign.region, 1);
        assert_eq!(m.campaign.emails[0].subject, "Endurance");
    }

    #[test]
    fn day_weather_time_and_de40_gap_to_sav_and_return() {
        use lm24_data::sav::*;
        let mut c = Championship::default();
        c.seasons[0].rounds[3].weather = 2;
        c.seasons[0].rounds[9].day_time = 3;
        c.seasons[1].rounds[0].weather = 1;
        c.seasons[1].rounds[9].day_time = 1;
        c.careers[2].mode_eb30 = 1;
        let b = c.to_sav(None, "x", "h", |_| Vec::new());
        let at = |a: usize| HEADER_SIZE + a - 0x1021_f1e0;
        assert_eq!(b[at(0x1022_eb34 + 12)], 2);
        assert_eq!(b[at(0x1022_eb64 + 36)], 3);
        assert_eq!(b[at(0x1023_e4bc)], 1);
        assert_eq!(b[at(0x1023_e4ec + 36)], 1);
        assert_eq!(b[at(0x1024_de40)], 1);
        let read = Championship::from_sav(&SavFile::from_bytes(b).unwrap());
        assert_eq!(read.seasons[0].rounds[3].weather, 2);
        assert_eq!(read.seasons[0].rounds[9].day_time, 3);
        assert_eq!(read.seasons[1].rounds[0].weather, 1);
        assert_eq!(read.seasons[1].rounds[9].day_time, 1);
        let mut m = Menus::default();
        m.campaign.seasons[0].rounds[3] = Round { track: 6, e60: 3, weather: 0, ..Round::default() };
        m.loaded("x", Some(read));
        let r = m.campaign.seasons[0].rounds[3];
        assert_eq!((r.track, r.e60, r.weather), (6, 3, 2));
        assert_eq!(m.game.mode_le_mans_1024de40, 1);
    }

    #[test]
    fn notes_points_and_places_in_class_gap_to_sav_and_return() {
        use lm24_data::sav::*;
        let mut c = Championship::default();
        c.careers[0].note_sum = 731;
        c.careers[0].round_points[0][3] = 10;
        c.careers[1].round_points[15][9] = 6;
        c.careers[2].note_sum = 100;
        c.careers[2].best_place_in_class = [2, 0, 1];
        let b = c.to_sav(None, "x", "h", |_| Vec::new());
        let t = HEADER_SIZE + TRAILER_OFFSET;
        assert_eq!(b[t + 0x174..t + 0x178], 731i32.to_le_bytes());
        assert_eq!(b[t + 0x22 + 3], 10);
        let r = Championship::from_sav(&SavFile::from_bytes(b).unwrap());
        for k in 0..3 {
            assert_eq!(r.careers[k].note_sum, c.careers[k].note_sum);
            assert_eq!(r.careers[k].round_points, c.careers[k].round_points);
            assert_eq!(r.careers[k].best_place_in_class, c.careers[k].best_place_in_class);
        }
    }

    /// `UnpackCareerSave`: the Sprint/Endurance inboxes are rebuilt through `FUN_10020640`
    /// (classes 1/8 remove the offers above, repeats do not go in, read flags come back by
    /// position) and the 24 Hours one through `FUN_10023530` (all unread); the active career stays.
    #[test]
    fn loading_rebuilds_emails_like_unpack_career_save() {
        let email = |class: u8, team: u8, read: bool| Email {
            class,
            team,
            read,
            subject: "saved".into(),
            body: vec!["saved text".into()],
            model: None,
        };
        let mut c = Championship::default();
        c.region = 1;
        c.careers[0].emails = vec![
            email(6, 0x31, true),
            email(0, 0x10, true),
            email(1, 0x31, false),
            email(2, 0x10, true),
            email(2, 0x10, false),
        ];
        c.careers[1].emails = vec![email(6, 0x2d, true), email(3, 0x2c, true)];
        c.careers[2].emails = vec![email(7, 0x10, true)];
        c.rebuild_emails_from_sav(&mut crate::attract_24h::CrtRand::default());
        assert_eq!(c.region, 1, "the active one stays");
        let s = &c.careers[0].emails;
        let pairs: Vec<(u8, u8)> = s.iter().map(|e| (e.class, e.team)).collect();
        assert_eq!(pairs, [(1, 0x31), (2, 0x10)], "class 1 removes the offers; no repeat");
        let read: Vec<bool> = s.iter().map(|e| e.read).collect();
        assert_eq!(read, [true, true], "the flags of the first two saved, by position");
        assert!(s.iter().all(|e| e.model.is_some() && e.body.is_empty()), "new letter");
        let e = &c.careers[1].emails;
        assert_eq!(e.len(), 1, "0x2c is not an e-mail team");
        assert!(e[0].read && e[0].model.is_some_and(|m| m < OFFER_CARDS));
        let l = &c.careers[2].emails;
        assert_eq!((l.len(), l[0].read), (1, false), "24 Hours: all unread");
    }

    /// **Everything the Championship saves comes back equal** after saving and loading: every field
    /// [`Championship::from_sav`] reads comes out of [`Championship::to_sav`] (the 3 careers, the
    /// tail and the extra offer flags).
    #[test]
    fn whole_championship_goes_to_sav_and_back_equal() {
        use lm24_data::sav::*;
        let mut c = Championship {
            name: "DUKE".into(),
            region: 1,
            stage: 2,
            ..Championship::default()
        };
        for (r, k) in c.careers.iter_mut().enumerate() {
            let r8 = r as u8;
            k.round = 3 + r8;
            k.player_team = 0x22 + r8;
            k.view_team = 0x31 + r8;
            k.emails = (0..9u8)
                .map(|i| Email {
                    class: [0, 1, 6, 8][usize::from(i) % 4],
                    team: 0x10 + i,
                    read: i % 2 == 0,
                    subject: format!("Subject {r} {i}"),
                    body: vec![format!("line {i}"), "another".into()],
                    model: None,
                })
                .collect();
            k.selected = 7;
            k.first_visible = 3;
            k.standings = (0..16u8)
                .map(|i| Standing { team_id: 0x20 + i, points: u32::from(i) * 3 })
                .collect();
            k.round_points[2][4] = 10;
            k.note_sum = 450 + r as i32;
            k.best_place_in_class = [1, 2, 3];
            k.promised_team = Some(0x2d);
            k.mode_eb30 = 1;
        }
        c.seasons[0].rounds[1].weather = 2;
        c.seasons[1].rounds[8].day_time = 3;
        c.done_stages[5] = true;
        c.open_stages = [true; STAGES];
        c.unlocked_cars[4][2] = 0x51;
        c.cup_race[6] = 2;
        c.done_races[6][1] = 1;
        c.cup_victory[6][1] = true;
        c.extra_offers = [true, false, true];
        c.saved_tuning = [2, 0.75f32.to_bits(), 0, 2];
        let b = c.to_sav(None, "x", "h", |_| Vec::new());
        let t = lm24_data::sav::HEADER_SIZE + lm24_data::sav::TAIL_OFFSET;
        assert_eq!(&b[t + 0x320..t + 0x324], &2u32.to_le_bytes(), "tyres at tail+0x320");
        assert_eq!(&b[t + 0x324..t + 0x328], &0.75f32.to_bits().to_le_bytes(), "fuel");
        assert_eq!(&b[t + 0x334..t + 0x338], &2u32.to_le_bytes(), "steering at tail+0x334");
        let read = Championship::from_sav(&SavFile::from_bytes(b).unwrap());
        assert_eq!(read.extra_offers, c.extra_offers, "the flags DAT_1024e1c4/c8/cc");
        for k in 0..3 {
            assert_eq!(read.careers[k], c.careers[k], "career {k}");
        }
        assert_eq!(read, c);
    }

    #[test]
    fn cup_victory_goes_to_sav_and_lap() {
        use lm24_data::sav::*;
        let mut c = Championship::default();
        c.cup_victory[0][0] = true;
        c.cup_victory[3][9] = true;
        c.cup_victory[17][4] = true;
        c.done_races[3][8] = 7;
        let b = c.to_sav(None, "x", "h", |_| Vec::new());
        assert_eq!(b.len(), FILE_SIZE);
        let s = HEADER_SIZE + 0x2ECDA;
        assert_eq!(b[s], 1);
        assert_eq!(b[s + 1], 0);
        assert_eq!(b[s + 3 * 0x28 + 9], 1);
        assert_eq!(b[s + 17 * 0x28 + 4], 1);
        assert_eq!(b[s - 0xc + 3 * 0x28 + 8], 7);
        let r = Championship::from_sav(&SavFile::from_bytes(b).unwrap());
        assert_eq!(r.cup_victory, c.cup_victory);
        assert_eq!(r.done_races, c.done_races);
    }

    #[test]
    fn from_sav_reads_two_careers() {
        use lm24_data::sav::*;
        let mut d = vec![0u8; FILE_SIZE];
        let st = HEADER_SIZE;
        d[st + REGION_INDEX_OFFSET] = 1;
        d[st + STAGE_OFFSET] = 2;
        for (r, team, round) in [(0usize, 0x31u8, 3u8), (1, 0x14, 1)] {
            let t = st + r * REGION_STRIDE + TRAILER_OFFSET;
            d[t + TR_PLAYER_TEAM] = team;
            d[t + TR_ROUND] = round;
            d[t + TR_COUNT] = 1;
            let e = st + r * REGION_STRIDE + RECORDS_OFFSET;
            d[e + REC_CLASS] = 4;
            d[e + REC_TEAM_ID] = team;
        }
        let c = Championship::from_sav(&SavFile::from_bytes(d).unwrap());
        assert_eq!(c.region, 1);
        assert_eq!(c.stage, 2);
        assert_eq!(
            (c.careers[0].player_team, c.careers[0].round),
            (0x31, 3)
        );
        assert_eq!(
            (c.careers[1].player_team, c.careers[1].round),
            (0x14, 1)
        );
        assert_eq!(c.careers[0].emails.len(), 1);
        assert_eq!(c.careers[1].emails[0].team, 0x14);
        assert_eq!(c.player_team, 0x14, "the active one is that of region_index");
    }

    #[test]
    fn new_sprint_puts_two_offers_and_list_scrolls() {
        assert_eq!(offer_subject_in(0x49, 1), "Prototype Offre");
        assert_eq!(offer_subject_in(0x49, 2), "Prototyp Angebot");
        assert_eq!(offer_subject_in(0x49, 3), "Prototipo Oferta");
        assert_eq!(offer_subject_in(0x49, 4), "Prototipi Offerta");
        assert_eq!(offer_subject_in(0x49, 5), "Protótipo Oferta");
        assert_eq!(offer_subject_in(0x14, 2), "GT1 Angebot");
        assert_eq!(offer_subject_in(0x31, 5), "GT2 Oferta");
        let mut m = menus();
        m.campaign.region = 0;
        m.go_to(CHAMPIONSHIP);
        go_and_confirms(&mut m, 0);
        assert_eq!(m.screen, SELECT_MODE);
        assert_eq!(m.campaign.region, 1);
        m.go_to(EMAIL_LIST);
        let teams: Vec<u8> = m.campaign.emails.iter().map(|e| e.team).collect();
        assert_eq!(teams, vec![0x31, 0x2d]);
        assert!(m.campaign.emails.iter().all(|e| e.class == 6 && !e.read));
        m.run_step(Input::Low);
        assert_eq!(m.campaign.selected, 1);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL);
        assert!(m.campaign.emails[1].read && !m.campaign.emails[0].read);
        let mut c = Championship::default();
        c.emails = vec![
            c.emails.first().cloned().unwrap_or(Email {
                class: 4,
                ..Email::default()
            });
            9
        ];
        for i in 0..9 {
            c.selected = i;
            c.hit_scroll();
        }
        assert_eq!(c.first_visible, 3);
        c.selected = 2;
        c.hit_scroll();
        assert_eq!(c.first_visible, 2);
    }

    #[test]
    fn championship_advances_email_team_and_season() {
        let mut m = menus();
        m.teams_that_exist = (1..=90).collect();
        m.campaign = Championship {
            name: "Duke".into(),
            region: 0,
            stage: 6,
            careers: [
                Career {
                    round: 0,
                    emails: vec![
                        Email {
                            class: 6,
                            team: 0x31,
                            subject: "GT2 Offer".into(),
                            ..Email::default()
                        },
                        Email {
                            class: 4,
                            subject: "Welcome".into(),
                            ..Email::default()
                        },
                    ],
                    standings: vec![
                        Standing {
                            team_id: 7,
                            points: 100
                        };
                        16
                    ],
                    ..Career::default()
                },
                Career::default(),
                Career::default(),
            ],
            ..Championship::default()
        };
        m.options.video = ConfigVideo::with_resolution(1920, 1080);
        m.go_to(EMAIL_LIST);
        assert_eq!(m.screen, EMAIL_LIST);
        assert_eq!(m.items().len(), 2);
        let item = m.selected_item().unwrap();
        assert_eq!(m.item_text(&item), "GT2 Offer");
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL);
        let labels: Vec<String> = m.items().iter().map(|i| m.item_text(i)).collect();
        assert_eq!(labels, vec!["Sign for Team", "View Car", "Back"]);
        m.run_step(Input::Low);
        m.run_step(Input::Left);
        assert_eq!(m.block().selected, 0);
        m.run_step(Input::Right);
        m.run_step(Input::Return);
        assert_eq!(m.screen, EMAIL_LIST);
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.block().selected), (EMAIL, 0));
        m.run_step(Input::Right);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, VIEW_CAR);
        assert_eq!(m.campaign.view_team, 0x31);
        m.go_to(EMAIL);
        m.mut_block().selected = 0;
        m.run_step(Input::Confirm);
        assert_eq!(m.box_.expect("box").action, BoxAction::SignTeam);
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        assert_eq!(m.campaign.player_team, 0x31);
        let v: Vec<_> = m
            .campaign
            .emails
            .iter()
            .map(|e| (e.class, e.team, e.read, e.subject.as_str()))
            .collect();
        assert_eq!(v, [(1, 0x31, true, "GT2 Welcome Aboard!")]);
        assert_eq!(m.campaign.selected, 0);
        assert!(!m.already_saved, "signing clears 'already saved'");
        assert_eq!(m.screen, EMAIL);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        m.go_to(EMAIL_LIST);
        m.run_step(Input::Return);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        // 13 → 40 (New Season → Next Race).
        m.run_step(Input::Top);
        go_and_confirms(&mut m, 0);
        assert_eq!(m.screen, NEXT_RACE);
        assert_eq!(m.block().selected, 2);
        m.run_step(Input::Top);
        m.campaign.round = 0;
        m.campaign.seasons[0].rounds[0] = Round {
            track: 8,
            hour: 50400,
            weather: 0,
            ..Round::default()
        };
        let p = m.run_step(Input::Confirm);
        assert_eq!(m.game.state, Door::Race);
        assert!(p.contains(&Request::OpenRace));
        assert_eq!(m.game.session_kind, 3, "9/10 becomes 3 (Sprint)");
        assert_eq!(m.game.track_number, 8, "the track of round 0 of the calendar");
        assert_eq!(m.game.day_hour, 50400);
        assert_eq!(m.game.grid.car_number, 16);
        assert!(m.game.grid.cars[..15]
            .iter()
            .all(|&e| (31..=60).contains(&e)));
        let mut m2 = menus();
        m2.campaign.region = 1;
        m2.go_to(NEXT_RACE);
        m2.run_step(Input::Top);
        m2.run_step(Input::Confirm);
        assert_eq!(m2.game.session_kind, 4);
    }

    #[test]
    fn email_chooses_options_by_class() {
        for (class, expected) in [
            (0u8, vec!["Sign for Team", "View Car", "Back"]),
            (6, vec!["Sign for Team", "View Car", "Back"]),
            (1, vec!["Continue", "Back"]),
            (2, vec!["Continue", "Back"]),
            (3, vec!["Continue", "Back"]),
            (8, vec!["Continue", "Back"]),
            (4, vec!["Back"]),
            (9, vec!["Back"]),
        ] {
            let items = email_options(class);
            let labels: Vec<&str> = items
                .iter()
                .map(|i| match i.label {
                    Label::Fixed(s) => s,
                    _ => "?",
                })
                .collect();
            assert_eq!(labels, expected, "class {class}");
        }
    }

    #[test]
    fn time_attack_and_challenge_choose_trophy_and_kind() {
        let mut m = menus();
        m.go_to(ARCADE);
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (TIME_ATTACK_CHALLENGE, ARCADE));
        assert!(m.game.time_attack, "item 1 do 41 = Time Attack");
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CAR_SETUP);
        assert_eq!(m.campaign.stage, 6, "Time Attack GT2 Amateur");
        let mut m = menus();
        m.go_to(ARCADE);
        m.run_step(Input::Confirm);
        assert!(!m.game.time_attack, "item 0 do 41 = Challenge");
        let mut m = menus();
        // `DAT_1009332c == 0` = Time Attack → trophy04; `≠ 0` = Challenge → trophy02.
        assert_eq!(
            m.screen_video(CHALLENGE_TROPHY).as_deref(),
            Some("trophy02.avi")
        );
        m.game.time_attack = true;
        assert_eq!(
            m.screen_video(CHALLENGE_TROPHY).as_deref(),
            Some("trophy04.avi")
        );
        m.campaign.stage = 12;
        assert_eq!(
            m.screen_video(CHALLENGE_TROPHY).as_deref(),
            Some("trophy05.avi"),
            "stage >= 12 → the Reverse mode"
        );
        let mut m = menus();
        assert_eq!(
            m.screen_video(SPRINT_TROPHY),
            None,
            "without a team: no video"
        );
        m.campaign.careers[0].player_team = 0x20;
        m.campaign.careers[1].player_team = 0x20;
        assert_eq!(
            m.screen_video(SPRINT_TROPHY).as_deref(),
            Some("trophy03.avi")
        );
        m.campaign.region = 1;
        assert_eq!(
            m.screen_video(SPRINT_TROPHY).as_deref(),
            Some("trophy01.avi")
        );
        let mut m = menus();
        m.game.player_car = 5;
        m.game.grid.start_order[0] = 5;
        assert_eq!(
            m.screen_video(TROPHY_LE_MANS).as_deref(),
            Some("trophy06.avi")
        );
        m.game.grid.start_order[0] = 9;
        assert_eq!(m.screen_video(TROPHY_LE_MANS), None);
        m.campaign.careers[2].round = 1;
        assert_eq!(
            m.screen_video(TROPHY_LE_MANS).as_deref(),
            Some("trophy04.avi")
        );
    }

    #[test]
    fn screen_video_uses_table_measure_and_model_number() {
        let mut m = menus();
        m.game.player_car = 42;
        assert_eq!(m.screen_video(SELECT_CAR).as_deref(), Some("42.avi"));
        m.pending_language = 5;
        assert_eq!(
            m.screen_video(PLAYER_NAME).as_deref(),
            Some("flag5.avi")
        );
        assert_eq!(m.screen_video(MAIN_MENU), None);
    }


    #[test]
    fn screen_1_changes_adapter_and_resolution() {
        let mut m = menus();
        m.options.adapters = vec!["Glide".into(), "Primary Display Driver".into()];
        m.go_to(VIDEO_OPTIONS);
        m.run_step(Input::Right);
        assert_eq!(m.options.adapter, 1);
        m.run_step(Input::Right);
        assert_eq!(m.options.adapter, 1, "stops at the end");
        assert_eq!(
            m.options.adapters[0], "Glide",
            "index 0 is Glide"
        );
        m.run_step(Input::Low);
        assert_eq!(m.block().selected, 1);
        let before = m.options.video.resolution;
        m.run_step(Input::Right);
        assert_ne!(m.options.video.resolution, before);
        assert!(COMMON_RESOLUTIONS
            .iter()
            .any(|(l, a)| *l == m.options.video.resolution.width
                && *a == m.options.video.resolution.height));
        assert_eq!(m.options.resolution(), m.options.video.resolution);
        // Line 2 (improvement): the display mode, a list without wrap.
        m.run_step(Input::Low);
        assert_eq!(m.options.display_mode, DisplayMode::Windowed);
        m.run_step(Input::Right);
        assert_eq!(m.options.display_mode, DisplayMode::Borderless);
        // Borderless, the resolution changes too.
        m.run_step(Input::Top);
        let before = m.options.video.resolution;
        m.run_step(Input::Left);
        assert_ne!(m.options.video.resolution, before, "borderless, line 1 changes");
        m.run_step(Input::Low);
        m.run_step(Input::Right);
        m.run_step(Input::Right);
        assert_eq!(m.options.display_mode, DisplayMode::Fullscreen, "no wrap");
        // Line 3: *Back* returns to the previous screen.
        m.go_to(OPTIONS);
        m.go_to(VIDEO_OPTIONS);
        m.mut_block().selected = 3;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, OPTIONS);
    }

    #[test]
    fn v_sync_and_frame_limit_come_after_hd_sky_and_start_like_the_original() {
        for install in [false, true] {
            let mut m = menus();
            m.options.install = install;
            m.go_to(VIDEO_DETAIL);
            let items = m.items();
            let base = if install { 9 } else { 8 };
            assert_eq!(items.len(), base + 6, "the improvements and Back (install {install})");
            assert_eq!(m.detail_of_line(base), Some(HD_SKY));
            assert_eq!(m.detail_of_line(base + 1), Some(V_SYNC));
            assert_eq!(m.detail_of_line(base + 2), Some(FRAME_LIMIT));
            assert_eq!(m.detail_of_line(base + 3), Some(INTERPOLATION));
            assert_eq!(m.detail_of_line(base + 4), Some(MAX_DRAW_DISTANCE));
            assert_eq!(m.detail_of_line(base + 5), None, "Back");
            assert_eq!(m.options.detail.text(V_SYNC), "Off");
            assert_eq!(m.options.detail.fps_limit(), None, "no limit, like the original");
            m.mut_block().selected = base + 1;
            m.run_step(Input::Right);
            assert!(m.options.detail.vsync);
            m.mut_block().selected = base + 2;
            m.run_step(Input::Right);
            m.run_step(Input::Right);
            assert_eq!(m.options.detail.text(FRAME_LIMIT), "60");
            assert_eq!(m.options.detail.fps_limit(), Some(60));
            for _ in 0..20 {
                m.run_step(Input::Right);
            }
            assert_eq!(m.options.detail.fps_limit(), Some(240), "stops at the end");
        }
    }

    #[test]
    fn interpolation_comes_after_frame_limit_and_starts_on() {
        for install in [false, true] {
            let mut m = menus();
            m.options.install = install;
            m.go_to(VIDEO_DETAIL);
            let line = if install { 12 } else { 11 };
            assert_eq!(m.detail_of_line(line), Some(INTERPOLATION));
            assert_eq!(m.options.detail.text(INTERPOLATION), "On", "on by default");
            m.mut_block().selected = line;
            assert_eq!(m.run_step(Input::Right), vec![], "stops at On");
            assert_eq!(m.run_step(Input::Left), vec![Request::Sound(VALUE_SOUND)]);
            assert!(!m.options.detail.interpolation);
            m.run_step(Input::Right);
            assert!(m.options.detail.interpolation);
        }
    }

    #[test]
    fn max_draw_distance_comes_after_interpolation_and_starts_on() {
        for install in [false, true] {
            let mut m = menus();
            m.options.install = install;
            m.go_to(VIDEO_DETAIL);
            let line = if install { 13 } else { 12 };
            assert_eq!(m.detail_of_line(line), Some(MAX_DRAW_DISTANCE));
            assert_eq!(m.options.detail.text(MAX_DRAW_DISTANCE), "On", "on by default");
            m.mut_block().selected = line;
            assert_eq!(m.run_step(Input::Right), vec![], "stops at On");
            assert_eq!(m.run_step(Input::Left), vec![Request::Sound(VALUE_SOUND)]);
            assert!(!m.options.detail.max_draw_distance);
            assert_eq!(m.run_step(Input::Left), vec![], "stops at Off");
            m.run_step(Input::Right);
            assert!(m.options.detail.max_draw_distance);
        }
    }

    #[test]
    fn screen_8_has_9_options_and_changes_values() {
        assert_eq!(VIDEO_DETAIL_LABEL.len(), 14);
        assert_eq!(VIDEO_DETAIL_LABEL[MAX_DRAW_DISTANCE].name, "Max Draw Distance");
        assert_eq!(VIDEO_DETAIL_LABEL[HD_SKY].name, "HD Sky");
        assert_eq!(VIDEO_DETAIL_LABEL[V_SYNC].name, "V-Sync");
        assert_eq!(VIDEO_DETAIL_LABEL[FRAME_LIMIT].name, "Frame Limit");
        assert_eq!(VIDEO_DETAIL_LABEL[INTERPOLATION].name, "Interpolation");
        assert_eq!(VIDEO_DETAIL_LABEL[0].name, "Bilinear");
        assert_eq!(VIDEO_DETAIL_LABEL[5].name, "Car Detail");
        assert_eq!(VIDEO_DETAIL_LABEL[5].choices, &["Low", "Medium", "High", "Max"]);
        assert_eq!(VIDEO_DETAIL_LABEL[7].name, "Track Light");
        assert_eq!(VIDEO_DETAIL_LABEL[7].choices, &["Single", "All"]);
        assert_eq!(VIDEO_DETAIL_LABEL[8].name, "Force 2MB Textures");
        let mut m = menus();
        m.go_to(VIDEO_DETAIL);
        m.mut_block().selected = 5;
        // Car Detail (line 5) starts at Max (the improvement, on by default) with the original
        // field at High (`FUN_10019140`).
        assert_eq!(m.options.detail.text(5), "Max");
        assert_eq!(m.options.detail.values[5], 2, "the original field starts High");
        m.run_step(Input::Left);
        assert_eq!(m.options.detail.text(5), "High");
        m.run_step(Input::Right);
        assert_eq!(m.options.detail.text(5), "Max");
        assert!(m.options.detail.car_maximum);
        assert_eq!(m.options.detail.values[5], 2, "the lemans.ini field stays High");
        m.run_step(Input::Right);
        assert_eq!(m.options.detail.text(5), "Max", "stops at Max");
        m.run_step(Input::Left);
        assert_eq!(m.options.detail.text(5), "High");
        assert!(!m.options.detail.car_maximum);
        m.run_step(Input::Left);
        assert_eq!(m.options.detail.text(5), "Medium");
        m.run_step(Input::Left);
        assert_eq!(m.options.detail.text(5), "Low");
        m.run_step(Input::Left);
        assert_eq!(m.options.detail.text(5), "Low");
    }


    #[test]
    fn screen_1_item_3_is_back_and_goes_to_previous() {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(VIDEO_OPTIONS);
        // Item 2 is the *Display Mode* improvement; in the original *Back* was item 2.
        assert_eq!(screen_texts(&m), ["Adapter", "640x480x32", "Display Mode - Windowed", "Back"]);
        assert!(m.description().texts.contains(&"Back"));
        m.run_step(Input::Low);
        m.run_step(Input::Low);
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, OPTIONS);
        m.go_to(VIDEO_OPTIONS);
        m.previous = OPTIONS;
        m.run_step(Input::Return);
        assert_eq!(m.screen, OPTIONS);
    }

    #[test]
    fn adapter_and_resolution_brake_and_only_play_when_change() {
        let mut m = menus();
        m.options.adapters = vec!["Glide".into(), "Primary Display Driver".into()];
        m.go_to(VIDEO_OPTIONS);
        assert_eq!(
            m.run_step(Input::Left),
            vec![],
            "adapter 0: ← stops, no sound"
        );
        assert_eq!(m.run_step(Input::Right), vec![Request::Sound(VALUE_SOUND)]);
        assert_eq!(
            m.run_step(Input::Right),
            vec![],
            "adapter 1: → stops, no sound"
        );
        assert_eq!(m.options.adapter, 1);
        m.run_step(Input::Low);
        let list = m.options.mode_list();
        m.options.mode = 0;
        m.options.video.resolution = list[0];
        assert_eq!(m.run_step(Input::Left), vec![]);
        assert_eq!(m.options.resolution(), list[0]);
        let last = list.len() - 1;
        m.options.mode = last;
        m.options.video.resolution = list[last];
        assert_eq!(m.run_step(Input::Right), vec![]);
        assert_eq!(m.options.mode, last);
        assert_eq!(m.run_step(Input::Left), vec![Request::Sound(VALUE_SOUND)]);
        assert_eq!(m.options.video.resolution, list[last - 1]);
    }

    #[test]
    fn items_0_and_screen_1_1_are_adapter_and_mode() {
        let mut m = menus();
        m.options.adapters = vec!["Card A".into(), "Card B".into()];
        m.options.modes = vec![Resolution::new(800, 600), Resolution::new(1024, 768)];
        m.options.mode = 0;
        m.options.video.resolution = m.options.modes[0];
        m.go_to(VIDEO_OPTIONS);
        assert_eq!(screen_texts(&m), ["Card A", "800x600x32", "Display Mode - Windowed", "Back"]);
        m.run_step(Input::Right);
        assert_eq!(screen_texts(&m)[0], "Card B");
        m.run_step(Input::Low);
        m.run_step(Input::Right);
        assert_eq!(screen_texts(&m)[1], "1024x768x32");
    }

    #[test]
    fn resolution_comes_from_adapter_modes() {
        let mut o = Options::default();
        assert_eq!(o.mode_list().len(), COMMON_RESOLUTIONS.len());
        o.modes = vec![
            Resolution::new(512, 384),
            Resolution::new(640, 480),
            Resolution::new(800, 600),
        ];
        assert_eq!(o.mode_list(), o.modes);
        o.mode = 0;
        o.video.resolution = o.modes[0];
        assert!(o.cycle_resolution(1));
        assert_eq!(o.resolution(), Resolution::new(640, 480));
        assert!(o.cycle_resolution(1));
        assert!(!o.cycle_resolution(1), "stops at the last mode");
        assert_eq!(o.resolution(), Resolution::new(800, 600));
        o.set_resolution(Resolution::new(512, 384));
        assert_eq!(o.mode, 0);
        o.modes = (0..100).map(|i| Resolution::new(100 + i, 100)).collect();
        assert_eq!(o.mode_list().len(), MODE_MAXIMUM);
        o.adapters = vec!["A".into(), "B".into()];
        o.mode = 70;
        assert!(o.cycle_adapter(1));
        assert_eq!(o.mode, MODE_MAXIMUM - 1);
    }

    #[test]
    fn screen_8_has_9_items_without_install_and_last_and_back() {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(VIDEO_DETAIL);
        assert!(!m.options.install, "`FUN_10019140` sets install to 0");
        let t = screen_texts(&m);
        assert_eq!(t.len(), 14);
        assert_eq!(t[0], "Bilinear On");
        // Max (improvement) starts on.
        assert_eq!(t[5], "Car Detail Max");
        assert_eq!(t[7], "Track Light All");
        // The *HD Sky* improvement comes before *Back* (item 8 of the original, `DAT_101f26a8`).
        assert_eq!(t[8], "HD Sky Off");
        // The V-Sync and Frame Limit improvements follow.
        assert_eq!(t[9], "V-Sync Off");
        assert_eq!(t[10], "Frame Limit Off");
        // Then Interpolation (on by default).
        assert_eq!(t[11], "Interpolation On");
        assert_eq!(t[12], "Max Draw Distance On");
        assert_eq!(t[13], "Back");
        assert_eq!(m.description().texts[0], "Video Detail Options");
        assert_eq!((m.description().style, m.description().visible), (2, 5));
        // Left/right on *HD Sky* switch it on and stop.
        m.mut_block().selected = 8;
        assert_eq!(m.run_step(Input::Right), vec![Request::Sound(VALUE_SOUND)]);
        assert!(m.options.detail.hd_sky);
        assert_eq!(m.run_step(Input::Right), vec![], "stops at On");
        // Left/right on *Back* do nothing; Enter returns to the previous screen.
        m.mut_block().selected = 13;
        assert_eq!(m.run_step(Input::Right), vec![]);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, OPTIONS);
        m.go_to(VIDEO_DETAIL);
        m.previous = OPTIONS;
        m.run_step(Input::Return);
        assert_eq!(m.screen, OPTIONS);
    }

    #[test]
    fn screen_8_has_10_items_with_install_and_8_and_list_force_2mb() {
        let mut m = menus();
        m.options.install = true;
        m.go_to(OPTIONS);
        m.go_to(VIDEO_DETAIL);
        let t = screen_texts(&m);
        assert_eq!(t.len(), 15);
        assert_eq!(t[8], "Force 2MB Textures On");
        assert_eq!(t[9], "HD Sky Off");
        assert_eq!(t[10], "V-Sync Off");
        assert_eq!(t[11], "Frame Limit Off");
        assert_eq!(t[12], "Interpolation On");
        assert_eq!(t[13], "Max Draw Distance On");
        assert_eq!(t[14], "Back");
        m.mut_block().selected = 8;
        assert_eq!(m.run_step(Input::Left), vec![Request::Sound(VALUE_SOUND)]);
        assert!(!m.options.detail.force_2mb, "with install, Off stays");
        assert_eq!(m.run_step(Input::Left), vec![], "stops at Off");
        // Enter on 8 to 13 (lists) does not leave; on 14 it does.
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, VIDEO_DETAIL);
        for _ in 9..14 {
            m.run_step(Input::Low);
            m.run_step(Input::Confirm);
            assert_eq!(m.screen, VIDEO_DETAIL);
        }
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, OPTIONS);
    }

    #[test]
    fn lists_8_brake_in_tips() {
        let mut m = menus();
        m.go_to(VIDEO_DETAIL);
        for i in 0..FORCE_2MB {
            m.mut_block().selected = i;
            let n = VIDEO_DETAIL_LABEL[i].choices.len();
            for _ in 0..5 {
                m.run_step(Input::Right);
            }
            assert_eq!(
                m.options.detail.value(i) as usize,
                n - 1,
                "{} stops at the end",
                VIDEO_DETAIL_LABEL[i].name
            );
            assert_eq!(m.run_step(Input::Right), vec![]);
            for _ in 0..5 {
                m.run_step(Input::Left);
            }
            assert_eq!(
                m.options.detail.value(i),
                0,
                "{} stops at the start",
                VIDEO_DETAIL_LABEL[i].name
            );
            assert_eq!(m.run_step(Input::Left), vec![]);
        }
    }

    #[test]
    fn without_install_force_2mb_stays_always_on() {
        let mut m = menus();
        m.options.detail.force_2mb = false;
        m.go_to(VIDEO_DETAIL);
        assert!(m.options.detail.force_2mb, "on entry (the first drawing)");
        m.options.detail.force_2mb = false;
        m.run_step(Input::Nothing);
        assert!(
            m.options.detail.force_2mb,
            "on every step (`FUN_1002f920`)"
        );
        m.options.install = true;
        m.options.detail.force_2mb = false;
        m.run_step(Input::Nothing);
        assert!(!m.options.detail.force_2mb);
    }

    #[test]
    fn detail_origin_values_are_from_fun_10019140() {
        let d = VideoDetail::default();
        assert_eq!(d.values, [1, 1, 1, 1, 1, 2, 1, 1]);
        assert!(d.force_2mb);
        // The original field stays High; the line shows Max (improvement, on by default).
        assert_eq!(d.text(5), "Max");
        assert!(d.car_maximum);
        assert_eq!(d.text(7), "All");
    }


    fn with_devices() -> Menus {
        let mut m = menus();
        m.options.sound.devices = vec![
            SoundDevice {
                name: "A".into(),
                has_3d: true,
                som3d: true,
                speakers: 4,
            },
            SoundDevice {
                name: "B".into(),
                has_3d: false,
                som3d: false,
                speakers: 2,
            },
        ];
        m.options.sound.channels = 16;
        m.go_to(OPTIONS);
        m.go_to(SOUND_OPTIONS);
        m
    }

    fn screen_texts(m: &Menus) -> Vec<String> {
        m.items().iter().map(|i| m.item_text(i)).collect()
    }

    fn in_line(m: &mut Menus, line: usize) {
        m.mut_block().selected = line;
    }

    #[test]
    fn screen_2_has_original_8_items_and_music_line() {
        let mut m = with_devices();
        m.options.sound.sound_volume = 0.5;
        assert_eq!(m.items().len(), 11);
        assert_eq!(m.block().style, 2);
        assert_eq!(m.block().visible, 5);
        assert_eq!(
            screen_texts(&m),
            vec![
                "A",
                "3D Sound On",
                "Sound Vol",
                "Music Vol",
                "Commentary Vol",
                "Channels - 16",
                "Stereo",
                "Music Source - Audio CD",
                "CD Drive - Automatic",
                "Pause Music - On",
                "Back",
            ]
        );
        let bars: Vec<_> = m.items().iter().map(|i| m.item_bar(i)).collect();
        assert_eq!(
            bars,
            vec![
                None,
                None,
                Some(0.5),
                Some(1.0),
                Some(1.0),
                None,
                None,
                None,
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn screen_2_without_devices_stays_unavailable() {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(SOUND_OPTIONS);
        assert_eq!(
            screen_texts(&m),
            vec![
                "No Sound Available",
                "3D Sound Unavailable",
                "Sound Vol: Unavailable",
                "Music Vol: Unavailable",
                "Commentary Vol: Unavailable",
                "Channels: Unavailable",
                "Stereo: Unavailable",
                "Music Source - Audio CD",
                "CD Drive - Automatic",
                "Pause Music - On",
                "Back",
            ]
        );
        assert!(m.items().iter().all(|i| m.item_bar(i).is_none()));
        assert_eq!(m.options.sound.commentary_volume, 0.0);
        assert!(!m.options.sound.commentary_on());
        let before = m.options.sound.clone();
        for line in 0..7 {
            in_line(&mut m, line);
            for _ in 0..5 {
                let p = m.step_with_keys(Input::Right, false, true);
                assert!(p.is_empty(), "line {line}: {p:?}");
                m.step_with_keys(Input::Left, true, false);
            }
        }
        assert_eq!(m.options.sound, before);
    }

    #[test]
    fn screen_2_lists_brake_and_play_0xe_only_when_change() {
        let mut m = with_devices();
        for (line, n, initial) in [(0usize, 2usize, 0usize), (1, 2, 0), (5, 5, 1), (6, 5, 3)] {
            in_line(&mut m, line);
            let value = |m: &Menus| {
                let l = m.sound_lists;
                [l.device, l.som3d, 0, 0, 0, l.channels, l.speakers][line]
            };
            assert_eq!(value(&m), initial, "line {line} on entry");
            for k in initial + 1..n {
                assert_eq!(m.run_step(Input::Right), vec![Request::Sound(VALUE_SOUND)]);
                assert_eq!(value(&m), k);
            }
            assert!(
                m.run_step(Input::Right).is_empty(),
                "line {line} stops at the top"
            );
            assert_eq!(value(&m), n - 1);
            for _ in 0..n - 1 {
                m.run_step(Input::Left);
            }
            assert!(
                m.run_step(Input::Left).is_empty(),
                "line {line} stops at 0"
            );
            assert_eq!(value(&m), 0);
        }
    }

    #[test]
    fn screen_2_bars_move_001_per_frame_and_brake() {
        let mut m = with_devices();
        // Volumes at 0.8 (as in a `lemans.ini`; the default is 1.0, already at the top).
        let s = &mut m.options.sound;
        (s.sound_volume, s.music_volume, s.commentary_volume) = (0.8, 0.8, 0.8);
        for (line, field) in [(2usize, 0usize), (3, 1), (4, 2)] {
            let read = |m: &Menus| {
                let s = &m.options.sound;
                [s.sound_volume, s.music_volume, s.commentary_volume][field]
            };
            in_line(&mut m, line);
            m.run_step(Input::Right);
            assert_eq!(read(&m), 0.8);
            let mut p = Vec::new();
            for _ in 0..10 {
                p.extend(m.step_with_keys(Input::Nothing, false, true));
            }
            assert!((read(&m) - 0.9).abs() < 1e-4, "line {line}: {}", read(&m));
            assert!(p.is_empty(), "the bars play no sound: {p:?}");
            for _ in 0..50 {
                m.step_with_keys(Input::Nothing, false, true);
            }
            assert_eq!(read(&m), 1.0);
            for _ in 0..37 {
                m.step_with_keys(Input::Nothing, true, false);
            }
            assert!((read(&m) - 0.63).abs() < 1e-4, "line {line}: {}", read(&m));
            for _ in 0..100 {
                m.step_with_keys(Input::Nothing, true, false);
            }
            assert_eq!(read(&m), 0.0);
        }
        assert!(!m.options.sound.on(), "0.0 turns the sound off (FUN_1002ce00)");
        assert!(!m.options.sound.commentary_on());
    }

    #[test]
    fn line_7_chooses_of_where_comes_music() {
        for mut m in [with_devices(), {
            let mut m = menus();
            m.go_to(OPTIONS);
            m.go_to(SOUND_OPTIONS);
            m
        }] {
            in_line(&mut m, 7);
            assert_eq!(m.options.sound.music_origin, MusicOrigin::AudioCd);
            assert!(m.run_step(Input::Left).is_empty(), "stops at the CD");
            let p = m.run_step(Input::Right);
            assert!(p.contains(&Request::Sound(VALUE_SOUND)));
            assert_eq!(m.options.sound.music_origin, MusicOrigin::Folder);
            assert_eq!(m.sound_line_text(SoundLine::MusicOrigin), "Music Source - Folder");
            assert!(m.run_step(Input::Right).contains(&Request::Sound(VALUE_SOUND)));
            assert_eq!(m.options.sound.music_origin, MusicOrigin::MultimediaApp);
            assert_eq!(m.sound_line_text(SoundLine::MusicOrigin), "Music Source - Media App");
            assert!(m.run_step(Input::Right).is_empty(), "stops at the app");
        }
        let mut m = with_devices();
        m.options.sound.music_origin = MusicOrigin::Folder;
        m.go_to(SOUND_OPTIONS);
        assert_eq!(m.sound_lists.music_origin, 1);
    }

    #[test]
    fn line_cd_drive_chooses_between_automatic_and_readers_with_music() {
        let mut m = with_devices();
        m.options.sound.cd_readers = vec!["F:".into(), "J:".into()];
        in_line(&mut m, 8);
        assert_eq!(m.sound_line_text(SoundLine::CdReader), "CD Drive - Automatic");
        assert!(m.run_step(Input::Left).is_empty(), "stops at Automatic");
        let p = m.run_step(Input::Right);
        assert!(p.contains(&Request::Sound(VALUE_SOUND)));
        assert_eq!(m.options.sound.cd_reader.as_deref(), Some("F:"));
        m.run_step(Input::Right);
        assert_eq!(m.sound_line_text(SoundLine::CdReader), "CD Drive - J:");
        assert!(m.run_step(Input::Right).is_empty(), "stops at the last drive");
        m.run_step(Input::Left);
        m.run_step(Input::Left);
        assert_eq!(m.options.sound.cd_reader, None);
        m.options.sound.cd_reader = Some("K:".into());
        m.options.sound.cd_readers = vec!["J:".into()];
        assert_eq!(
            m.options.sound.cd_reader_choices(),
            vec![None, Some("J:".into()), Some("K:".into())]
        );
        let mut m = with_devices();
        m.options.sound.cd_readers = vec!["J:".into()];
        in_line(&mut m, 7);
        m.run_step(Input::Right);
        assert_eq!(m.options.sound.music_origin, MusicOrigin::Folder);
        assert!(!screen_texts(&m).iter().any(|t| t.starts_with("CD Drive")));
        in_line(&mut m, 8);
        m.run_step(Input::Right);
        assert_eq!(m.options.sound.cd_reader, None);
    }

    #[test]
    fn line_pause_music_turns_on_and_turns_off_before_back() {
        let mut m = with_devices();
        in_line(&mut m, 9);
        assert_eq!(m.sound_line_text(SoundLine::MusicPause), "Pause Music - On");
        assert!(m.run_step(Input::Right).is_empty(), "stops at On");
        let p = m.run_step(Input::Left);
        assert!(p.contains(&Request::Sound(VALUE_SOUND)));
        assert!(!m.options.sound.music_pause);
        assert_eq!(m.sound_line_text(SoundLine::MusicPause), "Pause Music - Off");
        assert!(m.run_step(Input::Left).is_empty(), "stops at Off");
        m.options.sound.music_origin = MusicOrigin::Folder;
        m.go_to(OPTIONS);
        m.go_to(SOUND_OPTIONS);
        in_line(&mut m, 8);
        m.run_step(Input::Right);
        assert!(m.options.sound.music_pause);
    }

    #[test]
    fn screen_2_lap_back_to_previous() {
        let mut m = with_devices();
        in_line(&mut m, 10);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, OPTIONS);
        let mut m = with_devices();
        m.options.sound.music_origin = MusicOrigin::Folder;
        m.go_to(OPTIONS);
        m.go_to(SOUND_OPTIONS);
        assert_eq!(m.items().len(), 10);
        in_line(&mut m, 9);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, OPTIONS);
        let mut m = with_devices();
        let p = m.run_step(Input::Return);
        assert_eq!(m.screen, OPTIONS);
        assert_eq!(p.first(), Some(&Request::Sound(ESCAPE_SOUND)));
    }

    #[test]
    fn line_5_writes_channels_and_6_speakers() {
        let mut m = with_devices();
        m.run_step(Input::Nothing);
        assert_eq!(m.options.sound.channels, 16);
        assert_eq!(m.options.sound.devices[0].speakers, 4);
        in_line(&mut m, 5);
        m.run_step(Input::Right);
        assert_eq!(m.options.sound.channels, 32);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SOUND_OPTIONS);
        assert_eq!(m.options.sound.channels, 32);
        in_line(&mut m, 6);
        m.run_step(Input::Right);
        assert_eq!(m.options.sound.devices[0].speakers, 5);
        assert_eq!(m.options.sound.channels, 32, "line 6 does not touch the channels");
        assert_eq!(
            m.options.sound.devices[1].speakers, 2,
            "the other device stays"
        );
    }

    #[test]
    fn speakers_wait_one_frame_when_channels_change() {
        let mut m = with_devices();
        m.sound_lists.channels = 3;
        m.sound_lists.speakers = 0;
        m.apply_sound();
        assert_eq!(m.options.sound.channels, 64);
        assert_eq!(m.options.sound.devices[0].speakers, 4, "not yet");
        m.apply_sound();
        assert_eq!(
            m.options.sound.devices[0].speakers, 1,
            "in the next frame"
        );
    }

    #[test]
    fn channel_line_has_unlimited() {
        let mut m = with_devices();
        in_line(&mut m, 5);
        for _ in 0..3 {
            m.run_step(Input::Right);
        }
        assert_eq!(m.options.sound.channels, CHANNELS_WITHOUT_LIMIT);
        assert_eq!(
            m.sound_line_text(SoundLine::Channels),
            "Channels - Unlimited"
        );
        assert_eq!(voice_limit(m.options.sound.channels), None);
        m.run_step(Input::Return);
        m.go_to(SOUND_OPTIONS);
        assert_eq!(m.sound_lists.channels, 4);
        in_line(&mut m, 5);
        m.run_step(Input::Left);
        assert_eq!(voice_limit(m.options.sound.channels), Some(64));
    }

    #[test]
    fn channels_outside_list_turn_32_and_after_0() {
        let mut m = menus();
        m.options.sound.devices = vec![SoundDevice {
            name: "A".into(),
            has_3d: false,
            som3d: false,
            speakers: 4,
        }];
        m.options.sound.channels = 40;
        m.go_to(SOUND_OPTIONS);
        assert_eq!(m.sound_lists.channels, 32);
        assert_eq!(m.sound_line_text(SoundLine::Channels), "Channels - ?");
        m.run_step(Input::Nothing);
        assert_eq!(m.options.sound.channels, 0);
    }

    #[test]
    fn the_3d_and_device_apply_how_drawing() {
        let mut m = with_devices();
        in_line(&mut m, 1);
        m.run_step(Input::Right);
        assert!(!m.options.sound.devices[0].som3d);
        assert_eq!(m.sound_line_text(SoundLine::Som3d), "3D Sound Off");
        in_line(&mut m, 0);
        m.run_step(Input::Right);
        assert_eq!(m.options.sound.device, 1);
        m.run_step(Input::Nothing);
        assert!(!m.options.sound.devices[1].som3d);
        assert_eq!(m.sound_line_text(SoundLine::Som3d), "3D Sound Off");
        m.go_to(OPTIONS);
        m.go_to(SOUND_OPTIONS);
        assert_eq!(
            m.sound_line_text(SoundLine::Som3d),
            "3D Sound Unavailable"
        );
        assert_eq!(
            m.block().selected,
            0,
            "the constructor selects line 0"
        );
    }

    #[test]
    fn screen_3_and_37_follow_original() {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(CONTROLLER_OPTIONS);
        let texts =
            |m: &Menus| -> Vec<String> { m.items().iter().map(|i| m.item_text(i)).collect() };
        m.options.controls = vec!["Keyboard".into(), "Wheel".into()];
        assert_eq!(
            texts(&m),
            [
                "Keyboard",
                "Define Controller",
                "Calibrate Unavailable",
                "Force Feedback Unavailable",
                "Back"
            ]
        );
        m.run_step(Input::Left);
        assert_eq!(m.options.controller, 0);
        assert!(m.run_step(Input::Right).contains(&Request::Sound(VALUE_SOUND)));
        assert!(!m.run_step(Input::Right).contains(&Request::Sound(VALUE_SOUND)));
        assert_eq!(m.options.controller, 1);
        m.mut_block().selected = 2;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CONTROLLER_OPTIONS);
        m.mut_block().selected = 3;
        m.run_step(Input::Right);
        assert!(!m.options.control_list.ffb_on);
        m.options.available_ffb = true;
        m.run_step(Input::Right);
        assert!(m.options.control_list.ffb_on);
        assert_eq!(m.item_text(&m.items()[3]), "Force Feedback On");
        m.mut_block().selected = 1;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SET_KEYS);

        m.go_to(OPTIONS);
        m.go_to(CONTROLLER_OPTIONS);
        m.options.control_list.analog = true;
        m.options.control_list.dead_zone_x = 0;
        m.options.control_list.sens_x = 0x1000;
        m.mut_block().selected = 2;
        assert_eq!(m.item_text(&m.items()[2]), "Calibrate Controller");
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CALIBRATION);
        assert_eq!(m.options.control_list.dead_zone_x, MINIMUM_CALIBRATION);
        assert_eq!(m.item_text(&m.items()[0]), "X Sensitivity  50");
        assert_eq!(m.item_text(&m.items()[2]), "X Dead Zone  0");
        let (s, z) = (ControlLine::SensitivityY, ControlLine::DeadZoneY);
        assert_eq!(n0_100_calibration(s, MINIMUM_CALIBRATION), Some(100));
        assert_eq!(n0_100_calibration(s, MAXIMUM_SENSITIVITY), Some(0));
        assert_eq!(n0_100_calibration(z, DEAD_MAXIMUM_ZONE), Some(100));
        assert_eq!(n0_100_calibration(z, 0), Some(0));
        assert_eq!(n0_100_calibration(z, (0x28 + 0xfd7) / 2), Some(50));
        m.mut_block().selected = 0;
        m.run_step(Input::Left);
        assert_eq!(m.options.control_list.sens_x, 0x1000 + 0x51);
        assert_eq!(m.item_text(&m.items()[0]), "X Sensitivity  49");
        for (key, lap, tip, text) in [
            (Input::Left, Input::Right, MAXIMUM_SENSITIVITY, "X Sensitivity  0"),
            (Input::Right, Input::Left, MINIMUM_CALIBRATION, "X Sensitivity  100"),
        ] {
            for _ in 0..110 {
                m.run_step(key);
            }
            assert_eq!(m.options.control_list.sens_x, tip);
            assert_eq!(m.item_text(&m.items()[0]), text);
            for _ in 0..50 {
                m.run_step(lap);
            }
            assert_eq!(m.options.control_list.sens_x, DIRECT_SENSITIVITY);
        }
        m.mut_block().selected = 2;
        m.run_step(Input::Right);
        assert_eq!(m.options.control_list.dead_zone_x, 0x28 + 0x50);
        m.run_step(Input::Left);
        m.run_step(Input::Left);
        assert_eq!(m.options.control_list.dead_zone_x, MINIMUM_CALIBRATION);
        m.run_step(Input::Return);
        assert_eq!(m.screen, CONTROLLER_OPTIONS);
        assert_eq!(m.previous, OPTIONS);
        m.run_step(Input::Return);
        assert_eq!(m.screen, OPTIONS);
    }

    #[test]
    fn pits_has_original_values() {
        assert!(!Pits::TurnedOff.on());
        assert!(Pits::Amateur.on());
        assert!(Pits::Professional.on());
        assert_eq!(Pits::Professional.index(), 2);
    }


    #[test]
    fn ui_scale_with_resolution() {
        let mut app = Application::start();
        app.menus.options.video = ConfigVideo::from_original();
        assert_eq!(app.ui_scale(), 1.0);
        // 1080p → ×2,25.
        app.menus.options.video = ConfigVideo::with_resolution(1920, 1080);
        assert!((app.ui_scale() - 2.25).abs() < 1e-6);
        app.menus.options.video = ConfigVideo::with_resolution(3840, 2160);
        assert!((app.ui_scale() - 4.5).abs() < 1e-6);
    }

    #[test]
    fn menu_and_race_are_one_only_application() {
        let mut app = Application::start();
        app.menus.tracks = vec![7];
        app.menus.models = vec![12];
        app.menus.game.player_car = 12;
        app.menus.options.video = ConfigVideo::with_resolution(2560, 1440);
        app.menus.options.language = 2;
        for _ in 0..4 {
            app.run_step(Input::Low);
        }
        assert_eq!(app.menus.block().selected, 4, "the starting selection");
        app.menus.go_to(SELECT_TRACK);
        app.run_step(Input::Confirm);
        assert!(app.in_race());
        assert_eq!(app.races, 1);
        let frames_in_menu = app.frames;
        app.run_step(Input::Low);
        app.run_step(Input::Confirm);
        assert_eq!(
            app.frames,
            frames_in_menu + 2,
            "the frames add up"
        );
        app.finish_race();
        assert!(!app.in_race());
        assert_eq!(app.menus.screen, SELECT_TRACK, "the screen stayed where it was");
        assert_eq!(app.menus.block().selected, 0);
        assert_eq!(app.menus.options.video.resolution.width, 2560);
        assert_eq!(app.menus.options.language, 2);
        assert_eq!(app.races, 1, "the count does not restart");
        app.run_step(Input::Return);
        assert_eq!(app.menus.screen, SELECT_CAR);
        app.menus.go_to(SELECT_TRACK);
        app.menus.mut_block().selected = 0;
        app.run_step(Input::Confirm);
        assert_eq!(app.races, 2);
        app.finish_race();
        assert!(app.report().contains("races in this application 2"));
    }

    #[test]
    fn report_shows_state_numbers() {
        let mut m = menus();
        m.tracks = vec![7];
        m.game.track_number = 7;
        m.campaign.region = 1;
        let r = m.report();
        for expected in [
            "screen 0",
            "Main menu",
            "gate Menus",
            "track 7",
            "English",
        ] {
            assert!(
                r.contains(expected),
                "the report lacks {expected:?}:\n{r}"
            );
        }
        let mut app = Application::start();
        app.run_step(Input::Nothing);
        let r = app.report();
        assert!(r.contains("frames 1"), "{r}");
        assert!(r.contains("lm24 frontend"), "{r}");
    }


    #[test]
    fn all_50_screens_answer_all_inputs() {
        let inputs = [
            Input::Nothing,
            Input::Top,
            Input::Low,
            Input::Left,
            Input::Right,
            Input::Confirm,
            Input::Return,
        ];
        for screen in 0..SCREEN_NUMBER as u8 {
            for e in inputs {
                let mut m = menus();
                m.tracks = vec![2, 3];
                m.models = vec![1, 2];
                m.campaign.emails = vec![Email {
                    class: 6,
                    team: 3,
                    read: false,
                    subject: "X".into(),
                    ..Email::default()
                }];
                m.campaign.standings = vec![
                    Standing {
                        team_id: 1,
                        points: 0
                    };
                    16
                ];
                m.go_to(screen);
                let _ = m.run_step(e);
                for _ in 0..12 {
                    let _ = m.run_step(Input::Low);
                    let _ = m.run_step(e);
                }
                assert!(
                    m.block().selected <= m.items().len().max(1),
                    "screen {screen}: selection outside the list"
                );
            }
        }
    }

    #[test]
    fn screen_11_follows_fun_1003b450() {
        let mut m = menus();
        let cups: Vec<Vec<u32>> = [
            [49, 50],
            [68, 69],
            [12, 2],
            [49, 50],
            [68, 69],
            [12, 2],
            [45, 32],
            [67, 74],
            [18, 19],
            [45, 32],
            [67, 74],
            [18, 19],
        ]
        .iter()
        .map(|t| t.to_vec())
        .chain(std::iter::repeat_n(vec![3, 34], 6))
        .collect();
        m.campaign.cup_initial_state(&cups);
        m.cup_cars = cups;
        m.game.player_car = 45;
        let p = m.go_to(SELECT_CAR);
        assert_eq!(
            m.select_cars,
            vec![2, 12, 18, 19, 32, 45, 49, 50, 67, 68, 69, 74]
        );
        assert_eq!(m.shown_car(), 45);
        assert!(p.contains(&Request::Video("45.avi".into())));
        m.car_position = 0;
        assert!(m.run_step(Input::Left).is_empty());
        assert_eq!(m.shown_car(), 2);
        m.car_position = 11;
        assert!(m.run_step(Input::Right).is_empty());
        assert_eq!(m.shown_car(), 74);
        assert!(m.run_step(Input::Low).is_empty());
        assert_eq!(m.run_step(Input::Confirm), vec![Request::Sound(ESCAPE_SOUND)]);
        assert_eq!(
            (m.screen, m.page(), m.game.player_car),
            (SELECT_CAR, 1, 45)
        );
        assert!(m.run_step(Input::Top).is_empty());
        for l in 1..=3 {
            assert_eq!(m.run_step(Input::Low), vec![Request::Sound(MOVE_SOUND)]);
            assert_eq!(m.car_setup_line, l);
        }
        assert!(m.run_step(Input::Low).is_empty());
        m.run_step(Input::Left);
        assert_eq!(m.game.adjustments.speedometer, Speedometer::Mph);
        m.run_step(Input::Left);
        assert_eq!(m.game.adjustments.speedometer, Speedometer::Kmh);
        assert_eq!(m.run_step(Input::Return), vec![Request::Sound(ESCAPE_SOUND)]);
        assert_eq!((m.screen, m.page()), (SELECT_CAR, 0));
        m.run_step(Input::Return);
        assert_eq!(m.screen, MAIN_MENU);
        m.go_to(SELECT_CAR);
        m.run_step(Input::Right);
        m.run_step(Input::Confirm);
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.game.player_car), (SELECT_TRACK, 49));
    }


    #[test]
    fn real_calendar_has_10_round_two_seasons() {
        let Some(seasons) = install_calendar() else {
            eprintln!("NOTE: game installation not found; test skipped.");
            return;
        };
        let mut tracks = Vec::new();
        let mut hours = Vec::new();
        for (e, season) in seasons.iter().enumerate() {
            for r in season.rounds {
                assert!(
                    (1..=40).contains(&r.track),
                    "season {e}: track {} outside 1..40",
                    r.track
                );
                assert!(r.weather < 8, "season {e}: unexpected weather {}", r.weather);
                tracks.push(r.track);
                hours.push(r.hour);
            }
        }
        assert_eq!(tracks.len(), 20, "2 seasons × 10 rounds");
        assert!(
            hours.iter().all(|h| *h == 50_400),
            "every round of lmcds.dat is at 14:00 (50400)"
        );
        eprintln!(
            "NOTE: lmcds.dat: 2 seasons of 10 rounds; tracks of season 0 = {:?}; time(round 0 of season 0) = {} (14:00)",
            &tracks[..10],
            hours[0]
        );
    }

    #[test]
    fn backgrounds_exist_in_real_pck_and_are_640x480() {
        let root = game_dir::root();
        let pck = game_dir::data_dir(&root)
            .join("Frontend")
            .join("lemans.pck");
        if !pck.is_file() {
            eprintln!("NOTE: lemans.pck not found; test skipped.");
            return;
        }
        let package = lm24_data::pck::PckFile::open(&pck).expect("lemans.pck should open");
        let mut seen = Vec::new();
        for e in SCREENS.iter() {
            let Some(name) = e.background else { continue };
            let entry = package
                .entry(name)
                .unwrap_or_else(|| panic!("background {name} (screen {}) does not exist in the .pck", e.number));
            let bytes = package.data_of(entry);
            let img = lm24_data::f24::F24Image::parse(bytes)
                .unwrap_or_else(|err| panic!("{name} is not a valid .f24: {err}"));
            assert_eq!(
                (img.width(), img.height()),
                (640, 480),
                "{name}: page backgrounds are 640×480"
            );
            seen.push(name);
        }
        seen.sort();
        eprintln!(
            "NOTE: {} backgrounds checked in the real .pck: {seen:?}",
            seen.len()
        );
    }


    #[test]
    fn the_45_has_constructor_5_items() {
        let d = &SCREENS[DRIVER_HISTORY as usize];
        let texts: Vec<_> = d
            .items
            .iter()
            .map(|i| match i.label {
                Label::Fixed(t) => t,
                _ => panic!("fixed label"),
            })
            .collect();
        assert_eq!(
            texts,
            [
                "Change Driver Name",
                "View CV",
                "Fastest Lap Records",
                "Load/Save Game",
                "Main Menu"
            ]
        );
        assert_eq!(d.visible, 5);
    }

    #[test]
    fn the_45_item_1_opens_21_and_21_lap_esc_to_45() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY);
        m.run_step(Input::Low);
        assert_eq!(m.block().selected, 1);
        let p = m.run_step(Input::Confirm);
        assert_eq!(m.screen, DRIVER_HISTORY_PROGRESS);
        assert!(p.contains(&Request::ChangedFromScreen(DRIVER_HISTORY_PROGRESS)));
        assert_eq!(m.progress_cursor, 0);
        m.run_step(Input::Return);
        assert_eq!(m.screen, DRIVER_HISTORY);
    }

    #[test]
    fn the_4_car_codes_open_the_test_race_at_le_mans() {
        for (code, car) in [
            ("Toyota1999", 0x14),
            ("1999Audi", 0x50),
            ("19BMW99", 0x51),
            ("Deboracing", 0x49),
        ] {
            let mut m = menus();
            m.game.fields.e44 = 77;
            write_in_45(&mut m, code);
            // During the second of the flash the gate is still closed.
            assert!(!m.advance_code(0.5).contains(&Request::OpenRace), "{code}");
            let p = m.advance_code(0.6);
            assert!(p.contains(&Request::OpenRace), "{code}: +0x1c = 3");
            let j = &m.game;
            assert_eq!(j.state, Door::Race, "{code}");
            assert_eq!(j.player_car, car, "{code}");
            assert_eq!(j.grid.car_number, 1);
            assert_eq!((j.grid.cars[0], j.grid.start_order[0]), (car, car));
            assert_eq!((j.session_kind, j.track_number, j.weather), (0, 7, 0));
            assert_eq!((j.day_hour, j.fields.e58, j.fields.e54, j.fields.c78), (0xc4e0, 0, 0, 0));
            assert_eq!((j.players, j.mode_le_mans), (0, 0));
            assert_eq!(j.factors, [0.5; 4]);
            assert_eq!(j.one_player, OnePlayer { e78: 1, e6c: 1, e68: 0.5 });
            // The branch does not write `+0x20e44`.
            assert_eq!(j.fields.e44, 77, "{code}");
            // `FUN_10024860` with weather 0 and *Time* line 0 (*Midnight*): `0x13` or `0x14`.
            assert!(matches!(j.fields.c44, 0x13 | 0x14), "{code}: sky {:#x}", j.fields.c44);
            // `+0x20e64 = 1`, fuel 0.5, downforce and direction 1.
            let a = j.race_tuning();
            assert_eq!((a.fuel, a.downforce, a.direction), (0.5, 1, 1));
            assert_eq!(a.tires, rain_tires(1, j.rain_20e60), "{code}");
        }
    }

    fn write_in_45(m: &mut Menus, text: &str) {
        m.go_to(DRIVER_HISTORY);
        m.execute(Action::ChangeName, &mut Vec::new());
        for _ in 0..15 {
            m.written_char('#');
        }
        for c in text.chars() {
            m.written_char(c);
        }
        m.written_char('^');
    }

    #[test]
    fn the_45_one_code_mark_effect_and_does_not_change_name() {
        for (i, code) in NAME_CODES.iter().enumerate() {
            let text = if i == 13 {
                code.to_uppercase()
            } else {
                code.to_string()
            };
            let mut m = menus();
            m.player_name = "DUKE".into();
            write_in_45(&mut m, &text);
            assert!(m.accepted_code, "{text}");
            assert_eq!(m.player_name, "DUKE", "{text}");
            assert_eq!(m.save_name, None, "{text}");
        }
    }

    #[test]
    fn the_45_one_name_normal_not_mark_effect() {
        let mut m = menus();
        m.player_name = "ANA".into();
        write_in_45(&mut m, "DUKE");
        assert!(!m.accepted_code);
        assert_eq!(m.player_name, "DUKE");
        assert_eq!(m.screen, DRIVER_HISTORY);
        assert_eq!(m.block().sub_state, 0, "DAT_101ef624 = 0");
    }

    #[test]
    fn screen_gap_45_codes_to_9_12_is_41() {
        for (code, screen) in [
            ("lemansoffers", EMAIL_LIST),
            ("Deboralm", EMAIL_LIST),
            ("endoffers", EMAIL_LIST),
            ("allthecarsnow", ARCADE),
            ("alltracksplease", ARCADE),
            ("prevoff", DRIVER_HISTORY),
            ("Toyota1999", DRIVER_HISTORY),
        ] {
            let mut m = menus();
            write_in_45(&mut m, code);
            assert_eq!(m.screen, DRIVER_HISTORY, "{code}");
            assert!(m.accepted_code, "{code}");
            assert!(m.code_flash(), "{code}");
            m.advance_code(0.9);
            assert_eq!(m.screen, DRIVER_HISTORY, "{code} a 0,9 s");
            assert!(m.accepted_code, "{code} a 0,9 s");
            m.advance_code(0.2);
            assert_eq!(m.screen, screen, "{code}");
            assert!(
                !m.accepted_code,
                "{code}: DAT_101e2e10 cleared after 1 s"
            );
            assert!(!m.code_flash(), "{code}");
        }
    }

    fn apply_code(m: &mut Menus, c: &str) {
        write_in_45(m, c);
        m.advance_code(1.1);
    }

    #[test]
    fn simple_state_45_codes_write_its_fields() {
        let mut m = menus();
        apply_code(&mut m, "makeitpeasy");
        assert!(m.easy);
        apply_code(&mut m, "makeitnormal");
        assert!(!m.easy);
        apply_code(&mut m, "prevoff");
        assert!(m.prevoff);
        apply_code(&mut m, "speedo2");
        assert_eq!(m.code_speedo, 1);
        apply_code(&mut m, "SPEEDO3");
        assert_eq!(m.code_speedo, 2);
        assert!(m.test_block.is_none());
        apply_code(&mut m, "19BMW99");
        assert_eq!(m.test_block.unwrap().e20e04, 0x51);
        apply_code(&mut m, "1999cheatcars");
        assert_eq!(m.campaign.extra_offers, [true; 3]);
        assert_eq!(m.screen, DRIVER_HISTORY);
    }

    #[test]
    fn the_45_alltracksplease_opens_6_closed_stages() {
        let mut m = menus();
        m.campaign.open_stages = [false; STAGES];
        apply_code(&mut m, "alltracksplease");
        assert!(m.campaign.open_stages[OPEN_STAGES_IN_START..]
            .iter()
            .all(|&a| a));
        assert!(m.campaign.open_stages[..OPEN_STAGES_IN_START]
            .iter()
            .all(|&a| !a));
        assert_eq!(m.screen, ARCADE);
        assert_eq!(m.open_tracks, [12, 13, 15, 18, 19, 16]);
    }

    #[test]
    fn loaded_game_opens_cup_tracks() {
        let mut m = menus();
        m.campaign.done_stages = [false; STAGES];
        m.campaign.done_stages[3..5].fill(true);
        m.loaded_game_tracks();
        assert!(m.open_tracks.is_empty());
        m.campaign.done_stages[5] = true;
        m.loaded_game_tracks();
        assert_eq!(m.open_tracks, CUP_TRACKS);
    }

    #[test]
    fn the_45_lemansoffers_and_deboralm_fill_24h_box() {
        let mut m = menus();
        apply_code(&mut m, "lemansoffers");
        let k = &m.campaign.careers[REGION_LE_MANS as usize];
        assert_eq!(k.emails.len(), 44);
        assert!(k
            .emails
            .iter()
            .all(|e| e.class == 7 && !e.read && e.team != 0x2c));
        assert_eq!(m.screen, EMAIL_LIST);
        let mut m = menus();
        apply_code(&mut m, "Deboralm");
        let k = &m.campaign.careers[REGION_LE_MANS as usize];
        assert_eq!(k.emails.len(), 1);
        assert_eq!((k.emails[0].class, k.emails[0].team), (7, 0x49));
    }

    #[test]
    fn the_45_flash_has_19_streaks_and_sound_0xd() {
        let mut m = menus();
        write_in_45(&mut m, "endoffers");
        let p = m.advance_code(0.1);
        assert!(p.contains(&Request::Sound(CODE_FLASH_SOUND)));
    }

    #[test]
    fn the_45_endoffers_fills_championship_box_and_activates_career_1() {
        let mut m = menus();
        apply_code(&mut m, "endoffers");
        assert_eq!(m.campaign.region, 1);
        let k = &m.campaign.careers[1];
        assert_eq!(k.emails.len(), 44);
        assert!(k.emails.iter().all(|e| e.class == 0 && !e.read));
        let teams: Vec<u8> = k.emails.iter().map(|e| e.team).collect();
        assert_eq!(teams, EMAIL_TEAMS[..44]);
        assert!(k.emails.iter().all(|e| matches!(e.model, Some(7..=20))));
        assert!(k.emails.iter().all(|e| e.subject.ends_with(" Offer")));
        assert_eq!(k.selected, 0);
        assert_eq!(m.screen, EMAIL_LIST);
    }

    #[test]
    fn flash_and_global_survives_output_45_and_resumes_accumulator() {
        let mut m = menus();
        write_in_45(&mut m, "endoffers");
        m.advance_code(0.3);
        m.go_to(CHAMPIONSHIP_SEASON);
        assert!(m.accepted_code);
        assert!(m.code_flash());
        let p = m.advance_code(0.6);
        assert!(p.contains(&Request::Sound(CODE_FLASH_SOUND)));
        assert!((m.flash_accumulator - 0.6).abs() < 1e-6);
        m.go_to(EMAIL_LIST);
        m.advance_code(0.3);
        assert!(m.accepted_code, "still 0.9 s");
        m.advance_code(0.2);
        assert!(!m.accepted_code && !m.code_flash());
        assert_eq!(m.flash_accumulator, 0.0);
        assert_eq!(m.screen, EMAIL_LIST);
    }

    #[test]
    fn flash_does_not_run_outside_screens_13_9_12_0() {
        let mut m = menus();
        write_in_45(&mut m, "endoffers");
        m.go_to(ARCADE);
        assert!(m.accepted_code && !m.code_flash());
        assert!(m.advance_code(2.0).is_empty());
        assert!(m.accepted_code);
    }

    #[test]
    fn flash_runs_on_10_only_with_the_new_cup_notice() {
        let mut m = menus();
        write_in_45(&mut m, "endoffers");
        m.go_to(TIME_ATTACK_CHALLENGE);
        m.cup.news_notice = false;
        assert!(!m.code_flash(), "without DAT_101e2988 screen 10 does not call FUN_10048220");
        assert!(m.advance_code(0.5).is_empty());
        m.cup.news_notice = true;
        assert!(m.code_flash());
        assert_eq!(m.advance_code(0.5), vec![Request::Sound(CODE_FLASH_SOUND)]);
        assert!(m.advance_code(0.6).is_empty(), "after 1.0 s DAT_101e2e10 is cleared");
        assert!(!m.accepted_code);
    }

    #[test]
    fn the_45_code_cancels_if_screen_change_during_flash() {
        let mut m = menus();
        write_in_45(&mut m, "endoffers");
        m.go_to(MAIN_MENU);
        m.advance_code(2.0);
        assert_eq!(m.screen, MAIN_MENU);
        assert!(!m.accepted_code);
        assert_eq!(m.pending_code, None);
    }

    #[test]
    fn the_36_and_46_do_not_accept_codes() {
        let mut m = menus();
        m.player_name = "DUKE".into();
        m.go_to(SAVE_GAME_NAME);
        m.save_name = Some(String::new());
        for c in "speedo2^".chars() {
            m.written_char(c);
        }
        assert_eq!(m.player_name, "speedo2");
        assert!(!m.accepted_code);
    }

    #[test]
    fn the_45_15_codes_has_measured_destination() {
        let destinations: [(usize, u8); 15] = [
            (0, DRIVER_HISTORY),
            (1, DRIVER_HISTORY),
            (2, DRIVER_HISTORY),
            (3, DRIVER_HISTORY),
            (4, ARCADE),
            (5, ARCADE),
            (6, EMAIL_LIST),
            (7, EMAIL_LIST),
            (8, DRIVER_HISTORY),
            (9, DRIVER_HISTORY),
            (10, EMAIL_LIST),
            (11, DRIVER_HISTORY),
            (12, DRIVER_HISTORY),
            (13, DRIVER_HISTORY),
            (14, DRIVER_HISTORY),
        ];
        for (i, screen) in destinations {
            let code = NAME_CODES[i];
            let mut m = menus();
            m.player_name = "DUKE".into();
            write_in_45(&mut m, code);
            assert_eq!(m.pending_code, Some(i), "{code}");
            m.advance_code(1.1);
            assert_eq!(m.screen, screen, "{code}");
            assert_eq!(m.player_name, "DUKE", "{code}");
            assert_eq!(m.pending_code, None, "{code}");
        }
    }

    #[test]
    fn the_45_uppercase_do_not_import_and_one_name_normal_does_not_arm_1_s() {
        let mut m = menus();
        write_in_45(&mut m, "LeMansOffers");
        assert_eq!(m.pending_code, Some(6));
        let mut m = menus();
        write_in_45(&mut m, "speedo4");
        assert_eq!(m.pending_code, None);
        assert!(!m.code_flash());
        assert_eq!(m.player_name, "speedo4");
    }

    #[test]
    fn the_45_confirmed_name_clears_sub_state() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY);
        m.blocks[DRIVER_HISTORY as usize].sub_state = 3;
        m.execute(Action::ChangeName, &mut Vec::new());
        for c in "ANA^".chars() {
            m.written_char(c);
        }
        assert_eq!(m.block().sub_state, 0, "DAT_101ef624 = 0");
        assert_eq!(m.screen, DRIVER_HISTORY);
    }

    #[test]
    fn the_45_name_only_closes_with_2_or_more_chars_and_cuts_to_15() {
        let mut m = menus();
        m.player_name = "DUKE".into();
        m.go_to(DRIVER_HISTORY);
        m.execute(Action::ChangeName, &mut Vec::new());
        for _ in 0..15 {
            m.written_char('#');
        }
        for c in "A^".chars() {
            m.written_char(c);
        }
        assert_eq!(m.save_name.as_deref(), Some("A"), "^ with 1 does not close");
        for c in "~BCDEFGHIJKLMNOPQRS".chars() {
            m.written_char(c);
        }
        assert_eq!(m.save_name.as_deref().map(str::len), Some(15));
        m.written_char('^');
        assert_eq!(m.player_name, "ABCDEFGHIJKLMNO");
    }

    #[test]
    fn the_45_esc_write_withdraws_without_change_name() {
        let mut m = menus();
        m.player_name = "DUKE".into();
        m.go_to(DRIVER_HISTORY);
        m.execute(Action::ChangeName, &mut Vec::new());
        m.written_char('!');
        assert_eq!(m.save_name, None);
        assert_eq!(m.player_name, "DUKE");
        assert_eq!(m.screen, DRIVER_HISTORY);
        assert_eq!(m.pending_code, None);
    }

    #[test]
    fn the_45_items_2_3_is_4_gap_to_39_46_and_0() {
        for (item, screen) in [(2usize, 39u8), (3, SAVE_GAME_NAME), (4, MAIN_MENU)] {
            let mut m = menus();
            m.go_to(DRIVER_HISTORY);
            for _ in 0..item {
                m.run_step(Input::Low);
            }
            m.run_step(Input::Confirm);
            assert_eq!(m.screen, screen, "item {item}");
            if item < 4 {
                assert_eq!(m.previous, DRIVER_HISTORY, "item {item}");
            }
        }
    }

    #[test]
    fn the_45_esc_goes_to_main_menu() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY);
        m.run_step(Input::Return);
        assert_eq!(m.screen, MAIN_MENU);
    }


    #[test]
    fn markers_21_follow_corner_filter() {
        let mut m = menus();
        m.campaign.done_stages = [true; STAGES];
        m.progress_cursor = 0;
        assert_eq!(
            m.marked_stages_in_progress(),
            vec![0, 1, 2, 3, 4, 5, 12, 13, 14]
        );
        m.progress_cursor = 1;
        assert_eq!(
            m.marked_stages_in_progress(),
            vec![6, 7, 8, 9, 10, 11, 15, 16, 17]
        );
        m.progress_cursor = 2;
        assert!(
            m.marked_stages_in_progress().is_empty(),
            "cursor 2 not modelled"
        );
        m.campaign.done_stages = [false; STAGES];
        m.campaign.done_stages[7] = true;
        m.progress_cursor = 1;
        assert_eq!(m.marked_stages_in_progress(), vec![7]);
        m.progress_animation.direction = 1;
        assert!(m.marked_stages_in_progress().is_empty());
    }

    #[test]
    fn origin_21_goes_from_0_to_minus_640_and_to() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY_PROGRESS);
        assert_eq!(m.progress_origin(), (0, 0));
        m.run_step(Input::Right);
        assert_eq!(m.progress_animation.direction, 1);
        assert_eq!(
            m.progress_origin(),
            (0, 0),
            "angle 0: still at the old corner"
        );
        let mut xs = vec![];
        for _ in 0..20 {
            m.advance_progress(1.0 / 30.0);
            xs.push(m.progress_origin().0);
        }
        assert!(
            xs.windows(2).all(|w| w[1] <= w[0]),
            "only moves left: {xs:?}"
        );
        assert_eq!(*xs.last().unwrap(), -640);
        assert_eq!(m.progress_animation.direction, 0, "stopped");
        assert_eq!(xs.iter().position(|&x| x == -640), Some(8), "{xs:?}");
        assert_eq!(xs[0], -119);
        m.run_step(Input::Low);
        m.advance_progress(1.0 / 30.0);
        assert_eq!(
            m.progress_origin(),
            (-640, -89),
            "ftol(sin(0,1885) * -480)"
        );
        m.advance_progress(1.0);
        m.run_step(Input::Left);
        m.advance_progress(1.0 / 30.0);
        assert_eq!(m.progress_origin(), (-640 + 119, -480));
        m.advance_progress(1.0);
        assert_eq!(m.progress_origin(), (0, -480));
    }

    #[test]
    fn during_animation_arrows_and_enter_do_not_count_and_esc_goes_to_45_without_sound() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY_PROGRESS);
        m.run_step(Input::Right);
        m.advance_progress(1.0 / 30.0);
        for e in [Input::Low, Input::Left, Input::Confirm] {
            assert!(m.run_step(e).is_empty(), "{e:?}");
            assert_eq!(
                (m.screen, m.progress_cursor),
                (DRIVER_HISTORY_PROGRESS, 1),
                "{e:?}"
            );
        }
        let p = m.run_step(Input::Return);
        assert_eq!(m.screen, DRIVER_HISTORY);
        let elevens = |p: &[Request]| p.iter().filter(|x| **x == Request::Sound(ESCAPE_SOUND)).count();
        assert_eq!(elevens(&p), 1, "without the 0xb: {p:?}");
        m.go_to(DRIVER_HISTORY_PROGRESS);
        assert_eq!(
            elevens(&m.run_step(Input::Return)),
            2,
            "stopped: the 0xb and the change"
        );
        m.go_to(DRIVER_HISTORY_PROGRESS);
        assert_eq!(m.progress_animation, ProgressAnimation::default());
    }


    #[test]
    fn screen_21_and_driver_history_progress() {
        let d = &SCREENS[DRIVER_HISTORY_PROGRESS as usize];
        assert_eq!(d.name, "Driver History (progress)");
        assert_eq!(d.texts, &["Driver History", "- Cycle", "Enter - Back"]);
        assert!(d.items.is_empty());
        assert_eq!(screen_background(DRIVER_HISTORY_PROGRESS), None);
    }

    #[test]
    fn the_21_esc_lap_to_45_with_sound_0xb() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY);
        m.go_to(DRIVER_HISTORY_PROGRESS);
        let p = m.run_step(Input::Return);
        assert_eq!(m.screen, DRIVER_HISTORY);
        assert_eq!(p.first(), Some(&Request::Sound(ESCAPE_SOUND)));
        assert!(p.contains(&Request::ChangedFromScreen(DRIVER_HISTORY)));
    }

    #[test]
    fn the_21_enter_lap_to_45() {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(DRIVER_HISTORY_PROGRESS);
        let p = m.run_step(Input::Confirm);
        assert_eq!(m.screen, DRIVER_HISTORY);
        assert!(p.contains(&Request::ChangedFromScreen(DRIVER_HISTORY)));
    }

    #[test]
    fn cursor_21_moves_in_grid_2x2_and_brakes() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY_PROGRESS);
        for (e, expected) in [
            (Input::Right, 1),
            (Input::Low, 3),
            (Input::Left, 2),
            (Input::Top, 0),
        ] {
            let p = m.run_step(e);
            assert_eq!(m.progress_cursor, expected, "{e:?}");
            assert!(p.is_empty(), "the arrows ask for nothing (no sound): {p:?}");
            m.advance_progress(1.0);
        }
        for (start, e) in [
            (0, Input::Left),
            (2, Input::Left),
            (1, Input::Right),
            (3, Input::Right),
            (0, Input::Top),
            (1, Input::Top),
            (2, Input::Low),
            (3, Input::Low),
        ] {
            m.progress_cursor = start;
            let p = m.run_step(e);
            assert_eq!(m.progress_cursor, start, "{e:?} stops at {start}");
            assert!(p.is_empty());
            assert_eq!(m.screen, DRIVER_HISTORY_PROGRESS);
        }
    }

    #[test]
    fn the_21_lap_0_cursor_to_enter() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY_PROGRESS);
        m.run_step(Input::Right);
        m.advance_progress(1.0);
        m.run_step(Input::Low);
        m.advance_progress(1.0);
        assert_eq!(m.progress_cursor, 3);
        m.run_step(Input::Return);
        m.go_to(DRIVER_HISTORY_PROGRESS);
        assert_eq!(m.progress_cursor, 0);
    }

    #[test]
    fn the_21_does_not_change_language() {
        let mut m = menus();
        m.options.language = 3;
        m.go_to(DRIVER_HISTORY_PROGRESS);
        for e in [
            Input::Left,
            Input::Right,
            Input::Top,
            Input::Low,
            Input::Nothing,
            Input::Right,
            Input::Low,
            Input::Confirm,
        ] {
            m.run_step(e);
            m.advance_progress(1.0);
            assert_eq!(m.options.language, 3, "{e:?}");
        }
        assert_eq!(m.screen, DRIVER_HISTORY);
    }

    #[test]
    fn with_controller_to_chosen_side_screen_5_edits_controller_map() {
        let mut m = Menus::new();
        m.options.controls = vec!["Keyboard".into(), "Wireless Controller".into()];
        m.options.controller_to_side = true;
        m.go_to(CONTROLLER_OPTIONS);
        let items = m.items();
        assert_eq!(m.item_text(&items[0]), "Controller Type - Gamepad");
        assert_eq!(m.item_text(&items[1]), "Define Keys");
        assert_eq!(m.item_text(&items[2]), "Define Controller");
        assert_eq!(items.len(), 5, "without the Force Feedback line (the DS4 is a joystick)");
        assert_eq!(m.item_text(&items[4]), "Back");
        assert!(!m.options.edit_controller());
        m.run_step(Input::Low);
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, SET_KEYS);
        assert!(m.options.edit_controller());
        assert_eq!(m.options.edited_map(), &Mapping::controller());
        assert_eq!(m.item_text(&ITEMS_SETS_KEYS[4]), "Gear Up - Btn 1");
        m.waiting_key = Some(4);
        assert!(m.captured_key(Binding::Button(5)));
        assert_eq!(m.options.controller_controls.bindings[4], Binding::Button(5));
        assert_eq!(m.options.control_list, Mapping::keyboard(), "the keyboard did not change");
        m.restore_keys();
        assert_eq!(m.options.controller_controls, Mapping::controller());
        m.options.setting = MapDevice::Keyboard;
        assert_eq!(m.item_text(&ITEMS_SETS_KEYS[0]), "Accelerate - A");
    }

    #[test]
    fn with_steering_wheel_on_screen_3_sets_steering_wheel_and_turns_on_ffb() {
        for controller in [false, true] {
            let mut m = Menus::new();
            m.options.controller_to_side = controller;
            m.options.steering_wheel_to_side = true;
            m.options.available_ffb = true;
            m.go_to(CONTROLLER_OPTIONS);
            let texts: Vec<String> = m.items().iter().map(|i| m.item_text(i)).collect();
            let expected = [
                "Controller Type - Wheel",
                "Define Keys",
                "Define Wheel",
                "Calibrate Controller",
                "Force Feedback On",
                "Back",
            ];
            assert_eq!(texts, expected);
            let w = texts.iter().position(|t| t == "Define Wheel").unwrap();
            m.mut_block().selected = w + 2;
            m.run_step(Input::Left);
            assert!(!m.options.steering_wheel_controls.ffb_on);
            assert_eq!(m.kind_0_item_values(), Some((2, 0)));
            m.run_step(Input::Right);
            assert!(m.options.steering_wheel_controls.ffb_on);
            m.mut_block().selected = w;
            m.run_step(Input::Confirm);
            assert_eq!(m.screen, SET_KEYS);
            assert!(m.options.edit_steering_wheel());
            assert_eq!(m.item_text(&ITEMS_SETS_KEYS[4]), "Gear Up - Btn 4");
            m.waiting_key = Some(4);
            assert!(m.captured_key(Binding::Button(40)));
            assert_eq!(m.options.steering_wheel_controls.bindings[4], Binding::Button(40));
            assert_eq!(m.options.control_list, Mapping::keyboard());
            assert_eq!(m.options.controller_controls, Mapping::controller());
            m.restore_keys();
            assert_eq!(m.options.steering_wheel_controls, Mapping::modern_steering_wheel());
        }
    }

    #[test]
    fn screen_3_line_0_chooses_active_device() {
        let mut m = Menus::new();
        assert_eq!(m.options.active_device(), MapDevice::Keyboard);
        m.options.controller_to_side = true;
        m.options.steering_wheel_to_side = true;
        m.go_to(CONTROLLER_OPTIONS);
        m.mut_block().selected = 0;
        assert_eq!(m.kind_0_item_values(), Some((3, 2)));
        assert!(!m.run_step(Input::Right).contains(&Request::Sound(VALUE_SOUND)), "stops at the end");
        assert!(m.run_step(Input::Left).contains(&Request::Sound(VALUE_SOUND)));
        assert_eq!(m.options.active_device(), MapDevice::Controller);
        assert_eq!(m.item_text(&m.items()[0]), "Controller Type - Gamepad");
        assert_eq!(m.kind_0_item_values(), Some((3, 1)));
        m.options.controller_to_side = false;
        assert_eq!(m.options.active_device(), MapDevice::SteeringWheel);
        assert_eq!(m.kind_0_item_values(), Some((2, 1)));
        m.run_step(Input::Right);
        m.options.controller_to_side = true;
        assert_eq!(m.options.active_device(), MapDevice::Controller);
        assert!(m.run_step(Input::Left).contains(&Request::Sound(VALUE_SOUND)));
        assert!(!m.run_step(Input::Left).contains(&Request::Sound(VALUE_SOUND)), "stops at the end");
        let texts: Vec<String> = m.items().iter().map(|i| m.item_text(i)).collect();
        let expected = ["Controller Type - Keyboard", "Define Keys", "Calibrate Unavailable", "Back"];
        assert_eq!(texts, expected);
        m.options.steering_wheel_to_side = false;
        assert_eq!(m.options.active_device(), MapDevice::Keyboard);
    }


    fn in_sets_keys() -> Menus {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(CONTROLLER_OPTIONS);
        m.go_to(SET_KEYS);
        m
    }

    #[test]
    fn screen_5_has_original_17_items() {
        let m = in_sets_keys();
        let texts: Vec<String> = m.items().iter().map(|i| m.item_text(i)).collect();
        assert_eq!(texts.len(), 17);
        assert_eq!(texts[0], "Accelerate - A");
        assert_eq!(texts[2], "Left - LEFT");
        assert_eq!(texts[8], "Change View - INSERT");
        assert_eq!(texts[14], "Camera Out - K");
        assert_eq!(texts[15], "Reset to Default");
        assert_eq!(texts[16], "Back");
        assert_eq!((m.description().style, m.description().visible), (2, 5));
    }

    #[test]
    fn screen_5_binding_names() {
        use crate::input::{Rule, Sense, AXIS_X, AXIS_Y};
        assert_eq!(binding_name(Binding::Nothing), "Empty");
        assert_eq!(binding_name(Binding::Button(3)), "Btn 3");
        assert_eq!(binding_name(Binding::Key(0x02)), "1");
        assert_eq!(binding_name(Binding::Key(0x0b)), "0");
        assert_eq!(binding_name(Binding::Key(0x1c)), "RETURN");
        assert_eq!(binding_name(Binding::Key(0x44)), "F10");
        assert_eq!(binding_name(Binding::Key(0xff)), "0xFF");
        let axis = |e: usize, s| Binding::Axis {
            axis: e as u8,
            sense: s,
            rule: Rule::Pedal,
        };
        assert_eq!(binding_name(axis(AXIS_Y, Sense::Negative)), "UP");
        assert_eq!(binding_name(axis(AXIS_Y, Sense::Positive)), "DOWN");
        assert_eq!(binding_name(axis(AXIS_X, Sense::Negative)), "LEFT");
        assert_eq!(binding_name(axis(AXIS_X, Sense::Positive)), "RIGHT");
    }

    #[test]
    fn enter_in_a_action_wait_and_wait_does_not_navigate() {
        let mut m = in_sets_keys();
        let p = m.run_step(Input::Confirm);
        assert_eq!(m.waiting_key, Some(0));
        assert!(p.is_empty(), "no sound: {p:?}");
        for e in [
            Input::Low,
            Input::Top,
            Input::Left,
            Input::Right,
            Input::Confirm,
        ] {
            assert!(m.run_step(e).is_empty());
            assert_eq!(m.block().selected, 0, "{e:?}");
            assert_eq!(m.waiting_key, Some(0), "{e:?}");
        }
        assert!(
            !in_sets_keys().captured_key(Binding::Key(0x10)),
            "without waiting nothing changes"
        );
    }

    #[test]
    fn repeated_key_changes_from_place() {
        let mut m = in_sets_keys();
        m.mut_block().selected = 3;
        m.run_step(Input::Confirm);
        assert_eq!(m.waiting_key, Some(3));
        assert!(m.captured_key(Binding::Key(0x1e)));
        assert_eq!(m.waiting_key, None);
        assert_eq!(m.options.control_list.bindings[3], Binding::Key(0x1e));
        assert_eq!(m.options.control_list.bindings[0], Binding::Nothing);
        assert_eq!(m.item_text(&m.items()[0]), "Accelerate - Empty");
        assert_eq!(m.options.control_list.bindings[1], Binding::Key(0x2c));
        m.run_step(Input::Confirm);
        m.captured_key(Binding::Key(0x1e));
        assert_eq!(m.options.control_list.bindings[3], Binding::Key(0x1e));
    }

    #[test]
    fn esc_in_wait_cancels_and_chooses_back() {
        let mut m = in_sets_keys();
        m.mut_block().selected = 4;
        m.run_step(Input::Confirm);
        let before = m.options.control_list.bindings;
        let p = m.run_step(Input::Return);
        assert_eq!(m.waiting_key, None);
        assert_eq!(m.options.control_list.bindings, before, "the line does not change");
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!(m.screen, CONTROLLER_OPTIONS);
        assert_eq!(m.previous, OPTIONS);
    }

    #[test]
    fn back_and_screen_5_gap_esc_to_3() {
        let mut m = in_sets_keys();
        m.mut_block().selected = 16;
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (CONTROLLER_OPTIONS, OPTIONS));
        let mut m = in_sets_keys();
        let p = m.run_step(Input::Return);
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!(m.screen, CONTROLLER_OPTIONS);
        m.run_step(Input::Return);
        assert_eq!(m.screen, OPTIONS);
    }

    #[test]
    fn reset_restores_only_keyboard_15_keys() {
        let mut m = in_sets_keys();
        m.options.control_list.bindings = [Binding::Button(2); 15];
        m.options.control_list.dead_zone_x = 0x99;
        m.options.control_list.sens_y = 0x777;
        m.options.control_list.ffb_on = true;
        m.mut_block().selected = RESET_LINE_KEYS;
        let p = m.run_step(Input::Confirm);
        assert!(p.is_empty(), "no sound: {p:?}");
        assert_eq!(m.screen, SET_KEYS);
        let expected: Vec<Binding> = lm24_data::keydll::KEYBOARD_DEFAULTS
            .iter()
            .map(|&t| Binding::Key(t))
            .collect();
        assert_eq!(m.options.control_list.bindings.to_vec(), expected);
        assert_eq!(m.options.control_list.dead_zone_x, 0x99);
        assert_eq!(m.options.control_list.sens_y, 0x777);
        assert!(m.options.control_list.ffb_on);
    }

    #[test]
    fn enter_in_5_zeros_selection_and_wait() {
        let mut m = in_sets_keys();
        m.mut_block().selected = 6;
        m.run_step(Input::Confirm);
        assert_eq!(m.waiting_key, Some(6));
        m.go_to(CONTROLLER_OPTIONS);
        m.go_to(SET_KEYS);
        assert_eq!(m.waiting_key, None);
        assert_eq!(m.block().selected, 0);
    }

    #[test]
    fn arrows_5_do_not_move_in_keys() {
        let mut m = in_sets_keys();
        let before = m.options.control_list.bindings;
        assert!(m.run_step(Input::Right).is_empty());
        assert!(m.run_step(Input::Left).is_empty());
        assert_eq!(m.options.control_list.bindings, before);
        assert_eq!(m.run_step(Input::Low), vec![Request::Sound(MOVE_SOUND)]);
    }

    fn no_36() -> Menus {
        let mut m = menus();
        m.go_to(PLAYER_NAME);
        m
    }

    #[test]
    fn screen_36_and_1o_start_player_name() {
        let m = no_36();
        let d = m.description();
        assert_eq!(d.name, "Player Name (first start)");
        assert_eq!(d.texts[0], "Enter Player Name");
        assert_eq!(&d.texts[1..], &LANGUAGES[..]);
        assert!(m.items().is_empty());
        assert!(!m.writing_name);
        assert!(m.player_name.is_empty(), "no default name");
    }

    #[test]
    fn arrows_36_change_pending_and_brake_in_0_and_5() {
        let mut m = no_36();
        assert_eq!(m.pending_language, 0);
        assert!(
            m.run_step(Input::Left).is_empty(),
            "stops at 0, without sound or video"
        );
        let p = m.run_step(Input::Right);
        assert_eq!(m.pending_language, 1);
        assert_eq!(
            p,
            vec![Request::Video("flag1.avi".into()), Request::Sound(VALUE_SOUND)]
        );
        assert_eq!(
            m.screen_video(PLAYER_NAME).as_deref(),
            Some("flag1.avi")
        );
        for _ in 0..10 {
            m.run_step(Input::Right);
        }
        assert_eq!(m.pending_language, 5);
        assert!(m.run_step(Input::Right).is_empty(), "stops at 5");
        assert!(m.run_step(Input::Top).is_empty());
        assert!(m.run_step(Input::Low).is_empty());
        assert_eq!(m.options.language, 0);
        m.run_step(Input::Confirm);
        assert_eq!(m.options.language, 5);
        assert!(m.writing_name);
        assert_eq!(m.screen, PLAYER_NAME);
    }

    #[test]
    fn pending_spawns_from_current_language_to_enter_in_36() {
        let mut m = menus();
        m.options.language = 3;
        m.go_to(PLAYER_NAME);
        assert_eq!(m.pending_language, 3);
        assert_eq!(
            m.screen_video(PLAYER_NAME).as_deref(),
            Some("flag3.avi")
        );
    }

    #[test]
    fn esc_in_36_does_not_make_nothing_in_two_phases() {
        let mut m = no_36();
        assert!(m.run_step(Input::Return).is_empty());
        assert_eq!(m.screen, PLAYER_NAME);
        m.run_step(Input::Confirm);
        assert!(m.run_step(Input::Return).is_empty());
        assert!(
            m.run_step(Input::Left).is_empty(),
            "in phase 2 the arrows do not change the language"
        );
        assert_eq!(m.screen, PLAYER_NAME);
        assert!(m.writing_name);
    }

    #[test]
    fn name_accepts_15_chars_and_cardinal_clears() {
        let mut m = no_36();
        assert!(m.written_char('x').is_empty());
        assert!(m.player_name.is_empty());
        m.run_step(Input::Confirm);
        for c in "ABCDEFGHIJKLMNOP".chars() {
            m.written_char(c);
        }
        assert_eq!(m.player_name, "ABCDEFGHIJKLMNO", "the 16th does not fit");
        m.written_char('#');
        assert_eq!(m.player_name, "ABCDEFGHIJKLMN");
        m.written_char('!');
        m.written_char('~');
        assert_eq!(m.player_name, "ABCDEFGHIJKLMN", "! and ~ ignored");
        for _ in 0..20 {
            m.written_char('#');
        }
        assert!(
            m.player_name.is_empty(),
            "# with an empty name breaks nothing"
        );
    }

    #[test]
    fn circumflex_confirms_only_with_2_chars_and_goes_to_0() {
        let mut m = no_36();
        m.run_step(Input::Right);
        m.run_step(Input::Confirm);
        assert!(m.written_char('^').is_empty(), "empty does not confirm");
        m.written_char('I');
        assert!(
            m.written_char('^').is_empty(),
            "1 character does not confirm (1 < len)"
        );
        assert_eq!(m.screen, PLAYER_NAME);
        m.written_char('v');
        let p = m.written_char('^');
        assert!(p.contains(&Request::ChangedFromScreen(MAIN_MENU)));
        assert_eq!(m.screen, MAIN_MENU);
        assert_eq!(m.player_name, "Iv");
        assert_eq!(m.options.language, 1);
        assert!(!m.writing_name);
        assert!(m.written_char('x').is_empty());
        assert_eq!(m.player_name, "Iv");
    }


    fn pair(m: &Menus) -> (Option<&'static str>, Option<&'static str>) {
        let r = m.footer();
        (r.left, r.right)
    }

    const SHIFT: Option<&str> = Some("Up/Down - Move Menu");
    const CHOOSE: Option<&str> = Some("Enter - Select");
    const LR: Option<&str> = Some("Left/Right - Select");

    #[test]
    fn screen_0_footer_and_screens_without_own_case_are_the_usual() {
        let mut m = menus();
        assert_eq!(pair(&m), (SHIFT, CHOOSE));
        m.go_to(OPTIONS);
        assert_eq!(pair(&m), (SHIFT, CHOOSE));
        // Screen 3 follows the line (`footers_of_3_and_37_follow_the_line`): on line 0, the list.
        m.go_to(CONTROLLER_OPTIONS);
        assert_eq!(pair(&m), (SHIFT, LR));
    }

    /// The footers of screen 3 (`FUN_1002f330`) and screen 37 (`FUN_1002ea50`).
    #[test]
    fn footers_of_3_and_37_follow_the_line() {
        let mut m = Menus::new();
        m.go_to(CALIBRATION);
        assert_eq!(m.footer(), Footer { left: None, right: Some("Left/Right - Increase/Decrease") });
        m.mut_block().selected = 4;
        assert_eq!(m.footer(), Footer { left: None, right: Some("Enter - Select") });
        // Screen 3 with the keyboard only: the device list, *Define Keys*, *Calibrate Unavailable*,
        // *Back*.
        let mut m = Menus::new();
        m.go_to(CONTROLLER_OPTIONS);
        let right = |m: &mut Menus, l: usize| {
            m.mut_block().selected = l;
            assert_eq!(m.footer().left, Some("Up/Down - Move Menu"));
            m.footer().right
        };
        let n = m.items().len();
        assert_eq!(right(&mut m, 0), Some("Left/Right - Select"));
        assert_eq!(right(&mut m, n - 1), Some("Enter - Select"));
        if let Some(c) = m
            .items()
            .iter()
            .position(|i| matches!(i.label, Label::Control(ControlLine::Calibrate)))
        {
            let expected = m.options.edited_map().analog.then_some("Enter - Select");
            assert_eq!(right(&mut m, c), expected);
        }
    }

    /// P1: `FUN_1001c720` copies the player's live tuning into the `.sav` copy when a race is
    /// opened from the menus; *Load … Le Mans* and the demo do not copy it.
    #[test]
    fn the_gate_keeps_the_player_tuning_for_the_sav() {
        let mut m = Menus::default();
        let mut p = Vec::new();
        m.game.adjustments.tires = Tires::Intermediate;
        m.game.adjustments.fuel = 0.8;
        m.game.adjustments.downforce = Downforce::High;
        m.game.adjustments.direction = Direction::Fast;
        let live = [Tires::Intermediate as u32, 0.8f32.to_bits(), Downforce::High as u32, 2];
        assert_eq!(m.game.player_tuning(), live);
        m.open_door(RaceOrigin::SelectTrack, &mut p);
        assert_eq!(m.campaign.saved_tuning, live);

        let mut r = Menus::default();
        r.campaign.saved_tuning = [9; 4];
        r.open_door(RaceOrigin::ResumeLeMans, &mut p);
        assert_eq!(r.campaign.saved_tuning, [9; 4], "FUN_1003eb20 without FUN_1001c720");

        let mut d = Menus::default();
        d.game.atrativo = true;
        d.campaign.saved_tuning = [9; 4];
        d.open_door(RaceOrigin::SelectTrack, &mut p);
        assert_eq!(d.campaign.saved_tuning, [9; 4], "the demo does not copy");
    }

    /// The `0x50` block of `lemans.ini`: `FUN_100186d0` reads it into the tuning and `FUN_10018cf0`
    /// writes it; the improvement always writes the player's, even with the gate open.
    #[test]
    fn the_lemans_ini_block_is_the_car_tuning() {
        let mut m = Menus::default();
        let read = [2, 0.7f32.to_bits(), 0, 1, 1, 2, 1, 1, 0, 142, 630];
        m.game.apply_tuning_block(&read);
        let a = m.game.adjustments;
        assert_eq!((a.tires, a.downforce, a.direction), (Tires::Intermediate, Downforce::Low, Direction::Fast));
        assert_eq!((a.box_, a.speedometer), (Transmission::Manual, Speedometer::Mph));
        assert!(a.traction_control && a.brake_assist);
        assert_eq!(m.game.tuning_block(), read[..8]);

        // Outside the list: the setting stays (documented deviation).
        m.game.apply_tuning_block(&[7, 0.7f32.to_bits(), 5, 1, 1, 9, 1, 1]);
        assert_eq!(m.game.adjustments.tires, Tires::Intermediate);

        // Improvement: with the race open (the cup imposes 0.5 / 1 / 1) the player's is written.
        let mut p = Vec::new();
        m.open_door(RaceOrigin::SelectTrack, &mut p);
        m.game.session_kind = 2;
        m.game.state = Door::Race;
        assert_eq!(m.game.race_tuning().fuel, 0.5, "the race imposes its own");
        assert_eq!(m.game.tuning_block(), read[..8], "lemans.ini keeps the player's");

        // Nor does the race's fuel 0 → 0.2 (`FUN_1001a370`) reach the file.
        m.game.adjustments.fuel = 0.0;
        m.game.session_kind = 5;
        assert_eq!(m.game.race_tuning().fuel.to_bits(), 0x3e4c_cccd);
        assert_eq!(m.game.tuning_block()[1], 0);
    }

    #[test]
    fn screen_1_footer_changes_in_back() {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(VIDEO_OPTIONS);
        for line in [0, 1, 2] {
            in_line(&mut m, line);
            assert_eq!(pair(&m), (SHIFT, LR), "line {line}");
        }
        in_line(&mut m, 3);
        assert_eq!(pair(&m), (SHIFT, CHOOSE));
    }

    #[test]
    fn screen_2_footer_with_devices_follows_line() {
        let mut m = with_devices();
        let expected = [
            LR,
            LR,
            Some("Left/Right - Increase/Decrease"),
            Some("Left/Right - Increase/Decrease"),
            Some("Left/Right - Increase/Decrease"),
            LR,
            LR,
            LR,
            CHOOSE,
        ];
        for (line, right) in expected.into_iter().enumerate() {
            in_line(&mut m, line);
            assert_eq!(pair(&m), (SHIFT, right), "line {line}");
        }
    }

    #[test]
    fn screen_2_line_0_footer_only_with_more_of_one_device() {
        let mut m = with_devices();
        m.options.sound.devices.truncate(1);
        in_line(&mut m, 0);
        assert_eq!(pair(&m), (SHIFT, None));
    }

    #[test]
    fn screen_2_line_1_footer_only_if_device_has_3d() {
        let mut m = with_devices();
        in_line(&mut m, 1);
        assert_eq!(pair(&m), (SHIFT, LR), "'A' has 3D");
        m.options.sound.device = 1;
        assert_eq!(pair(&m), (SHIFT, None), "'B' has no 3D");
    }

    #[test]
    fn screen_2_footer_without_devices_only_in_line_6() {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(SOUND_OPTIONS);
        for line in 0..9 {
            in_line(&mut m, line);
            let right = match line {
                6 => CHOOSE,
                7 => LR,
                _ => None,
            };
            assert_eq!(pair(&m), (SHIFT, right), "line {line}");
        }
    }

    #[test]
    fn screen_5_some_footer_in_wait() {
        let mut m = in_sets_keys();
        assert_eq!(pair(&m), (SHIFT, Some("Enter - Change Key")));
        m.run_step(Input::Confirm);
        assert!(m.waiting_key.is_some());
        assert_eq!(pair(&m), (None, None));
    }

    #[test]
    fn screen_8_footer_only_has_enter_in_line_9() {
        let mut m = menus();
        m.go_to(OPTIONS);
        m.go_to(VIDEO_DETAIL);
        for line in 0..14 {
            in_line(&mut m, line);
            // Without install, Back (8 in the original, 13 with the improvements) gets L/R
            // (`0x1002fc15`).
            assert_eq!(pair(&m), (SHIFT, LR), "line {line}");
        }
        m.options.install = true;
        m.go_to(VIDEO_DETAIL);
        in_line(&mut m, 8);
        assert_eq!(pair(&m), (SHIFT, LR), "the Force 2MB list");
        for line in 9..14 {
            in_line(&mut m, line);
            assert_eq!(pair(&m), (SHIFT, LR), "the improvements (line {line})");
        }
        in_line(&mut m, 14);
        assert_eq!(pair(&m), (SHIFT, CHOOSE), "Back with an installation");
    }

    #[test]
    fn screen_21_footer_is_cycle_and_back() {
        let mut m = menus();
        m.go_to(DRIVER_HISTORY);
        m.go_to(DRIVER_HISTORY_PROGRESS);
        assert_eq!(pair(&m), (Some("- Cycle"), Some("Enter - Back")));
    }

    #[test]
    fn footer_follows_language() {
        let mut m = with_devices();
        in_line(&mut m, 2);
        m.options.language = 5;
        assert_eq!(
            pair(&m),
            (
                Some("Acima/Abaixo - Mover Menu"),
                Some("Esquerda/Direita - Aumentar/Diminuir")
            )
        );
        m.options.language = 2;
        in_line(&mut m, 0);
        assert_eq!(pair(&m).1, Some("Links/Rechts - Auswählen"));
        m.options.language = 1;
        m.go_to(DRIVER_HISTORY_PROGRESS);
        assert_eq!(pair(&m), (Some("- Changer"), Some("Entrée - Retour")));
        let mut k = in_sets_keys();
        k.options.language = 4;
        assert_eq!(pair(&k).1, Some("Invio - Cambia Tasto"));
    }


    fn no_38(item_track: usize) -> Menus {
        let mut m = Menus::new();
        m.go_to(DRIVER_HISTORY);
        m.mut_block().selected = 2;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, FASTEST_LAP_RECORDS);
        m.mut_block().selected = item_track;
        m.run_step(Input::Confirm);
        m
    }

    #[test]
    fn screen_39_has_14_tracks_and_back_and_esc_lap_to_45() {
        let mut m = Menus::new();
        m.go_to(DRIVER_HISTORY);
        m.mut_block().selected = 2;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, FASTEST_LAP_RECORDS);
        assert_eq!(screen_background(FASTEST_LAP_RECORDS), Some("no3.f24"));
        let texts: Vec<String> = m.items().iter().map(|i| m.item_text(i)).collect();
        assert_eq!(texts.len(), 15);
        assert_eq!(texts[0], "Maison Blanche");
        assert_eq!(texts[5], "Le Mans");
        assert_eq!(texts[8], "Maison Blanche 2");
        assert_eq!(texts[13], "Mulsanne 2");
        assert_eq!(texts[14], "Back");
        assert_eq!(m.block().visible, 5);
        m.run_step(Input::Return);
        assert_eq!(m.screen, DRIVER_HISTORY);
    }

    #[test]
    fn each_item_39_puts_switch_track_and_opens_38() {
        for (i, track) in RECORD_TRACKS.iter().enumerate() {
            let m = no_38(i);
            assert_eq!(m.screen, LAP_RECORDS, "item {i}");
            assert_eq!(m.record_track, *track, "item {i}");
            assert_eq!((m.record_column, m.record_line), (0, 0));
        }
        let mut m = Menus::new();
        m.go_to(FASTEST_LAP_RECORDS);
        m.mut_block().selected = 14;
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, DRIVER_HISTORY);
    }

    #[test]
    fn enter_and_esc_38_return_to_animation_39_same_to_middle() {
        let mut m = no_38(5);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, FASTEST_LAP_RECORDS);
        assert_eq!(m.block().selected, 5, "screen 39 remembers the track");
        m.run_step(Input::Confirm);
        m.run_step(Input::Right);
        assert_ne!(m.record_animation.direction, 0);
        let p = m.run_step(Input::Return);
        assert_eq!(m.screen, FASTEST_LAP_RECORDS);
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
    }

    /// Entering 38 does not clear the animation (`DAT_101ece24` and `DAT_101e2d50` are only written
    /// by the arrows and by the end of the animation): leaving half way through a → and coming
    /// back finishes it on the new entry, at column −1.
    #[test]
    fn interrupted_38_animation_resumes_on_next_entry() {
        let mut m = no_38(5);
        m.run_step(Input::Right);
        m.advance_records(0.1);
        let a = m.record_animation;
        assert_eq!(a.direction, 3);
        m.run_step(Input::Return);
        m.advance_records(1.0);
        assert_eq!(m.record_animation, a, "outside 38 it stays still");
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, LAP_RECORDS);
        assert_eq!(m.record_animation, a);
        assert_eq!((m.record_column, m.record_line), (0, 0));
        m.advance_records(1.0);
        assert_eq!(m.record_column, -1);
        assert_eq!(m.record_animation.direction, 0);
    }

    #[test]
    fn arrows_38_slide_two_columns_and_three_lines_and_brake() {
        let mut m = no_38(0);
        for e in [Input::Left, Input::Top] {
            let p = m.run_step(e);
            assert_eq!(m.record_animation.direction, 0, "{e:?}");
            assert!(p.is_empty(), "no sound: {p:?}");
        }
        m.run_step(Input::Right);
        assert_eq!(m.record_animation.direction, 3);
        m.run_step(Input::Low);
        assert_eq!(m.record_animation.direction, 3);
        m.advance_records(0.2);
        assert_eq!(m.record_animation.direction, 3);
        let (dx, dy) = m.record_displacement();
        assert!(dx < 0 && dx > -640 && dy == 0, "halfway: {dx} {dy}");
        m.advance_records(0.1);
        assert_eq!(
            (m.record_column, m.record_animation.direction),
            (-1, 0)
        );
        assert_eq!(m.record_displacement(), (-640, 0));
        m.run_step(Input::Right);
        assert_eq!(m.record_animation.direction, 0);
        m.run_step(Input::Left);
        assert_eq!(m.record_animation.direction, 4);
        m.advance_records(1.0);
        assert_eq!(m.record_column, 0);
        for expected in [-1, -2, -2] {
            m.run_step(Input::Low);
            m.advance_records(1.0);
            assert_eq!(m.record_line, expected);
        }
        assert_eq!(m.record_displacement(), (0, -960));
        m.run_step(Input::Top);
        assert_eq!(m.record_animation.direction, 2);
        m.advance_records(1.0);
        assert_eq!(m.record_line, -1);
        m.run_step(Input::Confirm);
        m.run_step(Input::Confirm);
        assert_eq!((m.record_column, m.record_line), (0, 0));
    }

    #[test]
    fn slip_38_uses_sine_and_truncates() {
        let mut m = no_38(0);
        m.record_animation = RecordAnimation {
            direction: 3,
            angle: 0.5,
        };
        let s = f64::from(0.5f32.sin());
        assert_eq!(m.record_displacement().0, (-s * 640.0) as i32);
        m.record_animation = RecordAnimation {
            direction: 1,
            angle: 0.5,
        };
        assert_eq!(m.record_displacement().1, (-s * 480.0) as i32);
    }

    #[test]
    fn record_time_follows_drawing() {
        assert_eq!(record_time(2164, 2), "1:12.13");
        assert_eq!(record_time(0, 2), "0:00.00");
        assert_eq!(record_time(30 * 60 * 12, 3), "12:00.00");
        assert_eq!(record_time(2164, 7), "2:17.04");
    }

    #[test]
    fn the_38_uses_track_rec_or_from_07_and_has_mode_footer() {
        use lm24_data::rec::RecordBlock;
        let block = |t: u32| RecordBlock {
            times: [t; 6],
            names: [[0; 16]; 6],
            extra: [0; 2],
        };
        let mut m = no_38(0);
        assert!(m.track_records().is_none(), "without files read");
        m.track_records.insert(7, vec![block(7); 6]);
        assert_eq!(
            m.track_records().unwrap()[0].times[0],
            7,
            "fallback: track07"
        );
        m.track_records.insert(2, vec![block(2); 6]);
        assert_eq!(m.track_records().unwrap()[0].times[0], 2);
        let r = m.footer();
        assert_eq!(
            (r.left, r.right),
            (Some("Left/Right - Modes"), Some("Up/Down - Classes"))
        );
        m.options.language = 5;
        assert_eq!(m.footer().right, Some("Setas Acima/Abaixo - Classes"));
        assert_eq!(screen_background(LAP_RECORDS), None);
    }
}

#[cfg(test)]
mod sky_index_tests {
    use super::*;

    #[test]
    fn tires_follow_rain_and_doors_fix_tuning() {
        for (p, e60, r) in [(0, 3, 0), (1, 2, 1), (0, 1, 2), (1, 0, 3), (3, 3, 1), (2, 2, 1), (3, 1, 2)] {
            assert_eq!(rain_tires(p, e60), r, "tyres {p} rain {e60}");
        }
        let mut j = Game::default();
        j.adjustments.tires = Tires::Hard;
        j.adjustments.fuel = 0.9;
        j.adjustments.downforce = Downforce::High;
        j.rain_20e60 = 0;
        let fixed = |tires| RaceTuning { tires, fuel: 0.5, downforce: 1, direction: 1 };
        for kind in [1, 2, 3, 9] {
            j.session_kind = kind;
            assert_eq!(j.race_tuning(), fixed(3), "type {kind}");
        }
        for kind in [4, 5, 10, 11] {
            j.session_kind = kind;
            let a = j.race_tuning();
            assert_eq!((a.tires, a.fuel), (0, 0.9), "type {kind}");
            assert_eq!(a.downforce, Downforce::High as u32);
        }
        j.session_kind = 0;
        assert_eq!(j.race_tuning(), fixed(3));
        j.players = 1;
        assert_eq!(j.race_tuning().tires, 0);
    }

    #[test]
    fn to_middle_day_with_sun_exits_one_from_sun_four_skies() {
        let seen: Vec<u32> = (0..4)
            .map(|r| practice_sky_index(0, 2, 2, || r))
            .collect();
        assert_eq!(seen, [1, 2, 3, 4]);
        assert_eq!(practice_sky_index(0, 1, 2, || 2), 7);
        assert_eq!(practice_sky_index(0, 3, 2, || 0), 8);
        assert_eq!(practice_sky_index(0, 0, 2, || 1), 0x14);
        assert_eq!(practice_sky_index(2, 2, 2, || 0), 0xc);
        assert_eq!(practice_sky_index(0, 2, 6, || 0), 0x13);
        assert_eq!(practice_sky_index(2, 1, 2, || 0), 0);
    }

    #[test]
    fn select_track_draws_sky_index_to_open_practice() {
        let mut m = Menus::default();
        let mut p = Vec::new();
        m.game.track_number = 2;
        m.game.weather = 0;
        m.hour_index = 2;
        m.open_door(RaceOrigin::SelectTrack, &mut p);
        assert_eq!(m.game.fields.e58, 2);
        assert!((1..=4).contains(&m.game.fields.c44), "{}", m.game.fields.c44);
    }

    /// The *Test Car* (screens 14/17) is type 0: `frontend_exit` draws the sky too (weather 0,
    /// *Time* line 2 → `{1, 2, 3, 4}`), over the gate's `+0x20c44 = 1`.
    #[test]
    fn the_test_car_draws_the_practice_sky_too() {
        for track in [4, 7] {
            let mut m = Menus::default();
            let mut p = Vec::new();
            m.game.attract_prng.srand(3);
            m.open_door(
                RaceOrigin::CarSetup { track, region: 0, endurance_eb30: 0 },
                &mut p,
            );
            assert_eq!((m.game.session_kind, m.game.fields.e58), (0, 2));
            assert!((1..=4).contains(&m.game.fields.c44), "{}", m.game.fields.c44);
        }
    }
}
