//! Connects the outer branches of the race frame (replay, name entry, pit menu, openings, visual
//! state) to the real types.
//!
//! These are adapters of the traits of `branches.rs` to `Race`, `car_sim::CarState`, the path nodes
//! of the AI and the Bevy resources.


use crate::race::Race;
use crate::frame_link::FrameBinding;
use crate::branches::*;
use bevy::prelude::*;
use std::path::PathBuf;

// ---- race data ----

/// One `VisualCar` per car (player first, then the AI); only `vel` comes from the engine.
pub fn visual_cars(c: &Race) -> Vec<Option<VisualCar>> {
    let options = &c.player.race_options;
    std::iter::once((&c.player.car, c.car_name.as_str()))
        .chain(c.ai.iter().map(|i| (&i.car, i.model.as_str())))
        .enumerate()
        .map(|(i, (car, model))| {
            // Without a player car (type 8) index 0 is not a car.
            if i == 0 && c.without_player() {
                return None;
            }
            Some(VisualCar {
                vel: car.vel,
                pos: car.pos,
                orient: car.orient,
                soft_brake: car.smooth_value,
                // `car+0x5b4` = o `nn` do `LMCARnn` (`CarAi::model`).
                number_5b4: crate::menus::car_number(model).map_or(0, |n| n as i32),
                body_damage: car.damage_zones,
                damage_on: options.pits_on && options.pro,
                // The drawing destination of the smoke: the list of car `i` (`Race::smoke`).
                smoke: c.smoke.lists.get(i).copied().unwrap_or_default(),
                ..Default::default()
            })
        })
        .collect()
}

/// Copies the headlights of the session (`+0x1c3`/`+0x100`) to the `VisualCar` (index 0 = player).
pub fn apply_headlights(cars: &mut [Option<VisualCar>], headlights: &[CarHeadlight]) {
    for (c, f) in cars.iter_mut().zip(headlights) {
        if let Some(c) = c {
            c.headlight_on = f.on;
            c.intensity_headlight = f.intensity;
        }
    }
}

/// The place of `RaceFrame` (`0x451462`), before drawing. Returns whether it ran.
pub fn frame_visual_state(
    c: &Race,
    running_intro: bool,
    cars: &mut Vec<Option<VisualCar>>,
    published: &mut FrameVisual,
) -> bool {
    *cars = visual_cars(c);
    state_before_render(
        running_intro,
        cars,
        c.steps as i64,
        published,
        |_, _| {},
    )
}

/// The cars of the list `0x4bd99c` with `pos` in Q6 and the node `+0x540`. The list is that of the
/// classification.
pub fn intro_cars(c: &Race) -> Vec<IntroCar> {
    let nodes = in_from_race(c);
    (0..c.n_in_table())
        .filter_map(|k| c.list_4bd99c_car(k))
        .filter_map(|ci| {
            if ci == 0 {
                Some((&c.player.car, c.car_name.as_str(), true))
            } else {
                c.ai.get(ci - 1).map(|i| (&i.car, i.model.as_str(), false))
            }
        })
        .map(|(car, model, player)| IntroCar {
            pos: car.pos,
            // `+0x540` is `CarState::node`, which the engine already keeps.
            node: if nodes.is_empty() {
                0
            } else {
                car.node.rem_euclid(nodes.len() as i32)
            },
            // `DAT_004bd988 == 4bd99c[i]`: without a player (mode 8) the table does not have it.
            player,
            lines: c
                .opening_lines
                .get(&model.to_ascii_uppercase())
                .copied()
                .unwrap_or_default(),
        })
        .collect()
}

/// The centres of the path nodes in `u` (the table `6c1ab4` that `0x40ddc0` reads).
pub fn in_from_race(c: &Race) -> Vec<[i32; 3]> {
    c.path.nodes.iter().map(|n| n.center.map(|v| v >> 6)).collect()
}

// ---- openings 1 and 2 ----

/// The real `IntroEffects`: `simulate_cars` hands over to the engine step (`FnMut`), the rest is
/// counted.
pub struct EffectsRealIntro<F: FnMut()> {
    pub simulate: F,
    pub prologues: u32,
    pub simulations: u32,
    /// The `com_Play(id)` asked for ([`opening_step`] passes them to the commentator).
    pub with_play: Vec<u32>,
    pub with_stop: u32,
    pub volume: u32,
    /// Last colour of `fill_screen` (not applied).
    pub last_color: Option<u32>,
    /// The headlights (`EffectsRealReplay::headlights`, lent by `opening_step`).
    pub headlights: Option<HeadlightState>,
}

impl<F: FnMut()> EffectsRealIntro<F> {
    pub fn new(simulate: F) -> Self {
        Self {
            simulate,
            prologues: 0,
            simulations: 0,
            with_play: Vec::new(),
            with_stop: 0,
            volume: 0,
            last_color: None,
            headlights: None,
        }
    }
}

impl<F: FnMut()> IntroEffects for EffectsRealIntro<F> {
    fn prologue(&mut self) {
        // 2 stores per car: [car+0x554]+0x1c3 / +0x100 (headlights). No sound.
        self.prologues += 1;
        if let Some(f) = self.headlights.as_mut() {
            f.prologue();
        }
    }
    fn with_play(&mut self, id: u32) {
        self.with_play.push(id);
    }
    fn with_stop(&mut self) {
        self.with_stop += 1;
    }
    fn sound_set_volume(&mut self) {
        self.volume += 1;
    }
    fn simulate_cars(&mut self) {
        self.simulations += 1;
        (self.simulate)();
    }
    fn fill_screen(&mut self, color: u32) {
        self.last_color = Some(color);
    }
}

/// The real `EffectsIntro2`: `FUN_0040f360` is one step of the race camera.
pub struct EffectsIntro2Real {
    pub prologues: u32,
    /// The lent headlights (the start of opening 2 is also `0x402420` + `0x40d420`).
    pub headlights: Option<HeadlightState>,
    /// The race camera of this step (from `frame_link`).
    pub race_camera: Camera2,
}

impl EffectsIntro2 for EffectsIntro2Real {
    fn prologue(&mut self) {
        self.prologues += 1;
        if let Some(f) = self.headlights.as_mut() {
            f.prologue();
        }
    }
    fn race_camera(&mut self, cam: &mut Camera2) {
        cam.pos = self.race_camera.pos;
        cam.axes = self.race_camera.axes;
    }
}

// ------------------------------------------------------------------ replay

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayAction {
    Build(ReplayTarget),
    Read(ReplayTarget),
    Viewport,
    /// `[0x4bc7dc]` = `0x402420`: headlights of everyone except the player (`void f(void)`).
    HeadlightsAllMinusPlayer,
    /// `[0x6c15d0]` = `0x40d420`: headlights of the player only.
    PlayerHeadlights,
}

/// A block of `0xABE2C` bytes (704 044 B): raw image, like the `_lwrite` of the original
/// (`0x42d040`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayBlock {
    pub bytes: Vec<u8>,
    /// The snapshot of the cars (`0x1C4 + i*0x27AC`): the `CarState` of the engine, player first.
    pub cars: Vec<lm24_data::car_sim::CarState>,
}

/// Frames that can be recorded before the recorder wraps around (`0x42db20`: `index < 54000`).
pub const WRITABLE_FRAMES: u32 = 54_000;

/// `N` (`0x6eac34`) in the header of the block.
pub const BLOCK_N_CARS: usize = 0x00C;

impl ReplayBlock {
    /// `0x42cdf0`: new block with `total = 54000`, `time = 0x7fffffff`, `index = 0`.
    pub fn new() -> Self {
        let mut b = Self {
            bytes: vec![0; REPLAY_BLOCK_BYTES],
            cars: Vec::new(),
        };
        b.set(TOTAL_BLOCK, WRITABLE_FRAMES);
        b.set(TIME_BLOCK, EMPTY_REPLAY);
        b.set(INDEX_BLOCK, 0);
        b
    }
    /// `0x42cdf0` (cars): takes a snapshot of the player + AI (up to 48) and writes `N` at `0x00C`.
    pub fn photograph(&mut self, c: &Race) {
        self.cars = std::iter::once(&c.player.car)
            .chain(c.ai.iter().map(|i| &i.car))
            .take(SLOT_BLOCK)
            .cloned()
            .collect();
        self.set(BLOCK_N_CARS, self.cars.len() as u32);
    }
    /// `0x42c9f0` (cars): puts the cars of the snapshot back; returns how many.
    pub fn restore(&self, c: &mut Race) -> usize {
        let mut n = 0;
        let destinations =
            std::iter::once(&mut c.player.car).chain(c.ai.iter_mut().map(|i| &mut i.car));
        for (d, s) in destinations.zip(self.cars.iter()) {
            *d = s.clone();
            n += 1;
        }
        n
    }
    pub fn set(&mut self, off: usize, v: u32) {
        self.bytes[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// The real `ReplayEffects`: records the requested actions and keeps the `0xABE2C` blocks in
/// memory.
#[derive(Default, Debug)]
pub struct EffectsRealReplay {
    /// State of the headlights. `None` = inputs not connected: the callbacks only record the
    /// action.
    pub headlights: Option<HeadlightState>,
    pub actions: Vec<ReplayAction>,
    pub blocks: Vec<(ReplayTarget, ReplayBlock)>,
    /// Requests to satisfy when the `Race` is at hand (`apply_pending`).
    pub by_build: Vec<ReplayTarget>,
    pub by_read: Vec<ReplayTarget>,
}

impl EffectsRealReplay {
    /// Satisfies the `build`/`read` asked for by the replay step: takes or restores the snapshot of
    /// the cars.
    pub fn apply_pending(&mut self, c: &mut Race) -> usize {
        let mut restored = 0;
        for target in std::mem::take(&mut self.by_build) {
            if let Some(b) = self.block(target) {
                b.photograph(c);
            }
        }
        for target in std::mem::take(&mut self.by_read) {
            if let Some(b) = self.block(target) {
                restored += b.restore(c);
            }
        }
        restored
    }
    pub fn block(&mut self, target: ReplayTarget) -> Option<&mut ReplayBlock> {
        self.blocks
            .iter_mut()
            .find(|(a, _)| *a == target)
            .map(|(_, b)| b)
    }
}

impl ReplayEffects for EffectsRealReplay {
    fn build(&mut self, target: ReplayTarget) {
        self.actions.push(ReplayAction::Build(target));
        self.blocks.retain(|(a, _)| *a != target);
        self.blocks.push((target, ReplayBlock::new()));
        self.by_build.push(target);
    }
    fn read(&mut self, target: ReplayTarget) {
        self.actions.push(ReplayAction::Read(target));
        self.by_read.push(target);
    }
    fn set_viewport(&mut self) {
        self.actions.push(ReplayAction::Viewport);
    }
    fn callback_4bc7dc(&mut self) {
        self.actions.push(ReplayAction::HeadlightsAllMinusPlayer);
        if let Some(f) = self.headlights.as_mut() {
            f.step_ai();
        }
    }
    fn callback_6c15d0(&mut self) {
        self.actions.push(ReplayAction::PlayerHeadlights);
        if let Some(f) = self.headlights.as_mut() {
            f.player_step();
        }
    }
}

// ---- name of the record ----

/// Reads the `.rec` (0x300 B): the inverse of `insert_and_serialize`.
pub fn read_rec(b: &[u8; REC_BYTES]) -> [RecClass; 6] {
    let u32_in = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let mut out = [RecClass::default(); 6];
    for (k, cl) in out.iter_mut().enumerate() {
        let base = k * REC_BYTE_CLASS;
        for i in 0..6 {
            cl.times[i] = u32_in(base + i * 4);
            cl.names[i].copy_from_slice(&b[base + REC_NAMES + i * 16..][..16]);
        }
        for i in 0..2 {
            cl.extra[i] = u32_in(base + REC_EXTRA + i * 4);
        }
    }
    out
}

/// The `Records` folder of the player's profile: where new `.rec` files are written and the first
/// place to read.
pub fn profile_record_folder() -> PathBuf {
    crate::replays::profile_folder(None).with_file_name("Records")
}

/// "Best 6 of the class": the position 1..6 of `time`, or -1 if it does not enter. `0x42d9cd`:
/// strict `<`.
pub fn position_in_record(c: &RecClass, time: u32) -> i32 {
    (0..6)
        .find(|&i| time < c.times[i])
        .map_or(-1, |i| i as i32 + 1)
}

/// Puts `NameState` in entry mode (`0x4bc81c != 0`) for a time that enters.
pub fn open_name(s: &mut NameState, class: usize, track: usize, time: u32) -> bool {
    s.class = class.min(5);
    s.track = track;
    s.time = time;
    s.input = NameInput::default();
    s.input.position = position_in_record(&s.rec[s.class], time);
    s.replay_mode = s.input.position >= 1;
    s.confirmed = !s.replay_mode;
    s.replay_mode
}

/// The real `NameEffects`: the `.rec` is written only to the given path (never to the game folder).
pub struct EffectsRealName {
    pub rec_path: Option<PathBuf>,
    pub enter: bool,
    pub drawings: u32,
    pub swaps: u32,
    pub end: u32,
    pub saved: u32,
    /// The text lines of the frame (what the name screen writes; used by the log and the tests).
    pub lines: Vec<String>,
    /// The drawing of the frame (`DrawNameEntry` `0x40a780`), in the order of the original; the HUD
    /// draws it.
    pub drawing: Vec<NameDrawing>,
}

/// A piece of `DrawNameEntry` (`0x40a780`), in pixels of 640x480.
#[derive(Debug, Clone, PartialEq)]
pub enum NameDrawing {
    /// `FUN_00406df0(0, y, 0x6c9f98, 0x32, 0x11,0x56,0xf1, 0xb,0x2e,0x7f)`: the blue band (top and
    /// bottom).
    Strip { y: i32 },
    /// `FUN_0048f340(font, y, spacing, text)`: text centred on the screen (`text` still with the 6
    /// languages).
    Centered {
        font: crate::race_hud::HudFont,
        y: i32,
        spacing: i32,
        text: String,
    },
    /// `FUN_00403860`/`FUN_00403090`: the `record` sprite of the track, 0x28x0x28, at `(x, y)`.
    Sprite { record: usize, x: i32, y: i32 },
    /// `FUN_0040a2a0(id, x, y, w, h)`: the bar `id` (0x29 blue, 0x2b red).
    Panel { id: u32, x: i32, y: i32, w: i32, h: i32 },
    /// `FUN_0048ee70(0x6fb73c, x, y, 1, text, ..., r, g, b)`: left aligned.
    Text { x: i32, y: i32, text: String, color: (u8, u8, u8) },
    /// `FUN_0041a060(0x6fb73c, x, y, ticks, r, g, b, 1)`: the time, right aligned.
    Time { x: i32, y: i32, ticks: u32, color: (u8, u8, u8) },
}

/// The names of the tracks at `0x70ec10 + i*0x40` (`FUN_00463600`, always called by
/// `FUN_00450320`).
pub const NAMES_70EC10: [&str; 20] = [
    "",
    "",
    "MAISON BLANCHE",
    "TERTRE ROUGE",
    "BUGATTI",
    "ARNAGE",
    "ANTARES NIGHT",
    "LE MANS",
    "ANTARES DAY",
    "MULSANNE",
    "",
    "",
    "MAISON BLANCHE 2",
    "TERTRE ROUGE 2",
    "",
    "ARNAGE 2",
    "ANTARES NIGHT 2",
    "",
    "ANTARES DAY 2",
    "MULSANNE 2",
];

/// `0x70c510` (literal `0x4a14c8`, `FUN_00463600`): the heading of the name screen.
pub const NEW_RECORD_TEXT: &str = "#NEW LAP RECORD|NOUVEAU RECORD DU TOUR|NEUER RUNDENREKORD|\
NUEVO R\u{c9}CORD DE VUELTA|NUOVO RECORD GIRO|NOVO RECORDE DA VOLTA";
/// `0x708910` (literal `0x4a1378`): base 0 (`0x6eac28 == 0`, or `1` with `0x6eae10 == 0`).
pub const ARCADE_TEXT: &str = "#ARCADE/#AMATEUR|ARCADE/AMATEUR|ARCADE/AMATEUR|ARCADE/AMATEUR|\
ARCADE/DILETTANTE|ARCADE/AMADOR";
/// `0x70cf10` (literal `0x4a13d8`): a base 1.
pub const PROFESSIONAL_TEXT: &str =
    "#PROFESSIONAL|PROFESSIONNEL|PROFI|PROFESIONAL|PROFESSIONISTA|PROFISSIONAL";
/// `0x70a910` (literal `0x4a1a50`): the title of the table.
pub const TEXT_ENTERS_NAME: &str =
    "#ENTER NAME|ENTRER LE NOM|NAMEN EINGEBEN|ENTRA NOMBRE|DIGITA IL NOME|INTRODUZIR NOME";
/// O sprite do `FUN_00403860` (`0x6f5528 = 0x6f43d0 + 111·0x28`) e o do `FUN_00403090` (110).
pub const LEFT_SPRITE: usize = 111;
pub const RIGHT_SPRITE: usize = 110;

/// The colour of `draw_input`: `PLAYER_COLOR` = the `(0xff, 0xff, 0)` of the new line
/// (`0x40aa8f`/`0x40aaa9`).
pub fn name_rgb(color: u32) -> (u8, u8, u8) {
    if color == PLAYER_COLOR {
        (0xff, 0xff, 0)
    } else {
        (0xff, 0xff, 0xff)
    }
}

impl EffectsRealName {
    pub fn new(rec_path: Option<PathBuf>) -> Self {
        Self {
            rec_path,
            enter: false,
            drawings: 0,
            swaps: 0,
            end: 0,
            saved: 0,
            lines: Vec::new(),
            drawing: Vec::new(),
        }
    }
}

impl NameEffects for EffectsRealName {
    fn background(&mut self) {
        self.drawings += 1;
        self.drawing.push(NameDrawing::Strip { y: 0 });
        self.drawing.push(NameDrawing::Centered {
            font: crate::race_hud::HudFont::Stopwatch,
            y: 0,
            spacing: 0,
            text: NEW_RECORD_TEXT.into(),
        });
    }
    fn track_name(&mut self, index: usize) {
        // `0x70ec10 + i*0x40` ([`NAMES_70EC10`], written by `FUN_00463600`).
        self.drawing.push(NameDrawing::Centered {
            font: crate::race_hud::HudFont::Split,
            y: 0x16,
            spacing: 1,
            text: NAMES_70EC10.get(index).copied().unwrap_or("").into(),
        });
    }
    fn pre_icon(&mut self, x: i32) {
        self.drawing.push(NameDrawing::Sprite {
            record: LEFT_SPRITE,
            x: 0x11,
            y: 5,
        });
        self.drawing.push(NameDrawing::Sprite {
            record: RIGHT_SPRITE,
            x,
            y: 5,
        });
    }
    fn icon(&mut self, i: NameIcon) {
        let text = match i {
            NameIcon::A => ARCADE_TEXT,
            NameIcon::B => PROFESSIONAL_TEXT,
        };
        self.drawing.push(NameDrawing::Centered {
            font: crate::race_hud::HudFont::Split,
            y: 0x21,
            spacing: 1,
            text: text.into(),
        });
    }
    fn panel(&mut self, id: u32, x: i32, y: i32, w: i32, h: i32) {
        self.drawing.push(NameDrawing::Panel { id, x, y, w, h });
    }
    fn title(&mut self, y: i32) {
        self.drawing.push(NameDrawing::Centered {
            font: crate::race_hud::HudFont::Stopwatch,
            y,
            spacing: 1,
            text: TEXT_ENTERS_NAME.into(),
        });
    }
    fn text(&mut self, x: i32, y: i32, s: &str, color: u32) {
        self.lines.push(s.to_string());
        self.drawing.push(NameDrawing::Text {
            x,
            y,
            text: s.to_string(),
            color: name_rgb(color),
        });
    }
    fn time(&mut self, x: i32, y: i32, t: u32, color: u32) {
        if let Some(l) = self.lines.last_mut() {
            l.push_str("   ");
            l.push_str(&lm24_data::rec::format_time(t));
        }
        self.drawing.push(NameDrawing::Time {
            x,
            y,
            ticks: t,
            color: name_rgb(color),
        });
    }
    fn close_panel(&mut self, y: i32) {
        self.drawing.push(NameDrawing::Strip { y });
    }
    fn buffer_swap(&mut self, _n: i32) {
        self.swaps += 1;
    }
    fn pressed_enter(&mut self) -> bool {
        self.enter
    }
    fn key_check_all(&mut self) {
        self.enter = false;
    }
    fn save_rec(&mut self, bytes: &[u8; REC_BYTES]) {
        self.saved += 1;
        if let Some(p) = &self.rec_path {
            if let Some(folder) = p.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(p, bytes);
        }
    }
    fn end_40db90(&mut self) {
        self.end += 1;
    }
}

// ------------------------------------------------------------------ menu do pit

/// The real `PitEffects`: records sounds/wheels/save/repair. The texts of the pages stay in English
/// (the HUD translates them).
#[derive(Default, Debug)]
pub struct EffectsRealPit {
    pub sounds: Vec<u32>,
    pub wheels: Vec<i32>,
    pub save: u32,
    pub repair: Vec<f32>,
}

impl PitEffects for EffectsRealPit {
    fn sound(&mut self, id: u32) {
        self.sounds.push(id);
    }
    fn wheels(&mut self, n: i32) {
        self.wheels.push(n);
    }
    fn save(&mut self) {
        self.save += 1;
    }
    fn repair(&mut self, f: f32) {
        self.repair.push(f);
    }
}

// ---- the Bevy resource ----

/// What the menu chose and the branches need (inserted in `Request::OpenRace`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RaceSession {
    /// `Game::session_kind` (the `0x6ea98c` of the original).
    pub session_kind: i32,
    /// The track number (1..40).
    pub track: u32,
    /// The name of the driver (`Menus::player_name`, up to 15 characters + NUL) -> `0x6eabd0`.
    pub driver_name: [u8; 16],
    /// The base of the `.rec` (`LoadTrackRecords` `0x42beb6`: 0 = ARCADE/AMATEUR, 1 =
    /// PROFESSIONAL).
    pub rec_base: usize,
    /// The block of the `.rec` (`base + 0/2/4` by `car+0x5b4`, [`crate::race_hud::record_class`]).
    pub rec_class: Option<usize>,
}

/// The name of the driver in 16 B (ASCII, up to 15 characters, the rest NUL).
pub fn name_16(s: &str) -> [u8; 16] {
    let mut n = [0u8; 16];
    for (i, b) in s
        .bytes()
        .filter(|b| b.is_ascii() && *b != 0)
        .take(MAX_NAME)
        .enumerate()
    {
        n[i] = b;
    }
    n
}

/// `DAT_004a939c` (1 or 2): the opening camera of the session, set in `FUN_004235d0`.
pub fn opening_kind(session_kind: i32) -> u8 {
    match session_kind {
        0 | 1 | 2 | 9 | 10 | 11 => 2,
        _ => 1,
    }
}

/// The name of the record being typed (the new screen of `Phase`): state and effects.
pub struct NameInTravel {
    pub state: NameState,
    pub fx: EffectsRealName,
    pub screen: NameScreen,
}

/// The state of every branch in a race (a Bevy resource).
#[derive(Resource)]
pub struct BranchesInRace {
    pub visual: Vec<Option<VisualCar>>,
    pub published: FrameVisual,
    pub intro1: Intro1,
    pub intro2: Intro2,
    pub replays: Replays,
    /// The replay of the event in the cups.
    pub replay: crate::replay::Replay,
    pub replay_car: ReplayCar,
    pub replay_effects: EffectsRealReplay,
    pub pit: PitMenu,
    pub pit_car: PitCar,
    pub frame: i64,
    /// `0x6ea98c` (only after [`BranchesInRace::start`]).
    pub session_kind: i32,
    /// 0 = no opening (default), 1/2 = `0x4a939c`.
    pub opening: u8,
    /// The camera that the opening publishes (`0x6fd418/428`, `0x70626c`); the `View` follows it.
    pub opening_camera: Camera2,
    /// The chase camera of the frame (`FUN_0040f360`, in `>> 6`), set by the frame before the
    /// opening.
    pub chase_camera: Option<Camera2>,
    /// `[body+0xd4]` (the minimum z of the car object), for the orbit.
    pub model_d4: i32,
    pub track: usize,
    /// The class (block of the `.rec`) of the car: that of the session
    /// ([`RaceSession::rec_class`]).
    pub class: Option<usize>,
    /// The base of the `.rec` of the session (chooses `ARCADE/AMATEUR` or `PROFESSIONAL` in the
    /// name screen).
    pub rec_base: usize,
    /// Where the `.rec` is read: first the profile, then the installation (read only).
    pub reading_rec: Vec<PathBuf>,
    /// Where it is written: only the profile folder, never the game folder.
    pub recording_rec: Option<PathBuf>,
    /// The name screen was already asked for at the exit (only once).
    pub request_name_in_output: bool,
    /// The arrival was already armed in this session.
    pub armed_arrival: bool,
    /// `DAT_004bc618`: the best lap of the player (`car+0x1e88`), copied when the event ends or the
    /// player gives up.
    pub best_in_end: Option<crate::laps::BestAndPartial>,
    pub name: Option<NameInTravel>,
    /// `0x6eabd0`: the name of the driver (16 B, NUL) that the name screen loads first.
    pub driver_name: [u8; 16],
    /// `0x4bc80c != 0`: the pit menu is open.
    pub pit_open_menu: bool,
    /// Improvement (24 Hours autosave): this stop already saved the race (once per stop).
    pub autosaved_this_stop: bool,
    pub pit_keys: PitKeys,
    pub pit_effects: EffectsRealPit,
    /// The 24 Hours: where the *SAVE GAME* of the menu saves the race.
    pub race_event: Option<crate::recorded_race::RecordableRace>,
    /// How many times `RaceFrame` called `(*DAT_004bc640)()` (`pos_step`).
    pub pos_call_step: u32,
    /// How many times the restart armed the opening again ([`Self::restart_opening`]).
    pub restarts: u32,
    /// The type variant ran (the load or the restart): in 3/4/5 the volume drops to half
    /// (`FUN_00426ad0/26fa0/26d20`); the frame applies it when there is sound.
    pub half_volume_requested: bool,
    /// Opening 1 ended on its own (`FUN_0040ddc0` `0x40dff9`): the volume goes back to `[0x6eac10]`.
    pub volume_to_restore: bool,
}

impl BranchesInRace {
    pub fn new() -> Self {
        Self {
            visual: Vec::new(),
            published: FrameVisual::default(),
            intro1: Intro1::new(),
            intro2: Intro2::pattern(MIN_HEIGHT),
            replays: Replays::default(),
            replay_car: ReplayCar::default(),
            replay_effects: EffectsRealReplay::default(),
            pit: PitMenu::default(),
            pit_car: PitCar::default(),
            race_event: None,
            frame: 0,
            session_kind: 0,
            opening: 0,
            opening_camera: Camera2::default(),
            chase_camera: None,
            model_d4: 0,
            track: 0,
            class: None,
            rec_base: 0,
            reading_rec: Vec::new(),
            recording_rec: None,
            replay: Default::default(),
            request_name_in_output: false,
            armed_arrival: false,
            best_in_end: None,
            name: None,
            driver_name: [0; 16],
            pit_open_menu: false,
            autosaved_this_stop: false,
            pit_keys: PitKeys::default(),
            pit_effects: EffectsRealPit::default(),
            pos_call_step: 0,
            restarts: 0,
            half_volume_requested: true,
            volume_to_restore: false,
        }
    }

    /// The start of the race (`Request::OpenRace`): chooses the opening and resets the two
    /// machines.
    pub fn start(&mut self, s: RaceSession, opening: u8) {
        self.session_kind = s.session_kind;
        self.opening = opening;
        self.intro1 = Intro1::new();
        self.intro2 = Intro2::pattern(MIN_HEIGHT);
        self.track = s.track as usize;
        self.driver_name = s.driver_name;
        // The block of the `.rec` that the HUD read (`LoadTrackRecords`): the name screen writes to
        // the same one.
        self.class = s.rec_class;
        self.rec_base = s.rec_base;
        let file = format!("track{:02}.rec", s.track);
        let profile = profile_record_folder().join(&file);
        let install = lm24_core::game_dir::data_dir(&lm24_core::game_dir::root())
            .join("records")
            .join(&file);
        self.reading_rec = vec![profile.clone(), install];
        self.recording_rec = Some(profile);
    }

    /// The headlights of each car (index 0 = player), with the `car+0x21c8` that the mode variant
    /// drew ([`crate::race::Race::headlight_hysteresis`]).
    pub fn start_headlights(&mut self, inputs: HeadlightInputs, hysteresis: Vec<i32>) {
        self.replay_effects.headlights = Some(HeadlightState::new(inputs, hysteresis));
    }

    /// Refreshes the inputs of the headlights (the light `0x6fd79c` changes with the clock) and
    /// the `car+0x21c8` (the restart draws it again in the mode variant).
    pub fn update_headlights(&mut self, inputs: HeadlightInputs, hysteresis: &[i32]) {
        if let Some(f) = self.replay_effects.headlights.as_mut() {
            f.inputs = inputs;
            if f.hysteresis.len() == hysteresis.len() {
                f.hysteresis.copy_from_slice(hysteresis);
            }
        }
    }

    /// `car[i]+0x1c3` / `+0x100` of car `i` (0 = player).
    pub fn car_headlight(&self, i: usize) -> Option<CarHeadlight> {
        self.replay_effects.headlights.as_ref()?.cars.get(i).copied()
    }

    /// The restart (`FUN_004668a0` -> `FUN_00420940` -> `FUN_004235d0`): the mode init turns the
    /// opening on again.
    pub fn restart_opening(&mut self) {
        println!(
            "restart: opening {} (session type {}), running before: {}",
            self.opening,
            self.session_kind,
            self.running_intro()
        );
        // `0x4668a0` runs the type variant again, which lowers the volume again.
        self.half_volume_requested = true;
        if self.opening == 0 {
            return;
        }
        self.intro1 = Intro1::new();
        self.intro2 = Intro2::pattern(MIN_HEIGHT);
        self.opening_camera = Camera2::default();
        self.chase_camera = None;
        self.restarts += 1;
    }

    /// `0x4a92c5 != 0`: the opening is still running.
    pub fn running_intro(&self) -> bool {
        match self.opening {
            1 => self.intro1.active,
            2 => self.intro2.active,
            _ => false,
        }
    }

    /// The camera that the opening published (`0x6fd418/428`), only while it runs and after its 1st
    /// step.
    pub fn opening_camera(&self) -> Option<Camera2> {
        (self.running_intro() && self.opening_camera.pos != [0; 3])
            .then_some(self.opening_camera)
    }

    /// The focal length (`0x6ee074`) of opening 1: 2048 on every path of `0x40ddc0`. The orbit
    /// (opening 2) does not change it.
    pub fn opening_focal(&self) -> Option<f32> {
        (self.opening == 1 && self.intro1.active)
            .then_some(f32::from_bits(crate::branches::DISTANCE_6EE074))
    }

    /// `0x4b0380` of the running opening (the hook `0x406f00` draws the flag only with `0 < counter
    /// < 100`).
    pub fn opening_counter(&self) -> Option<i32> {
        match self.opening {
            1 if self.intro1.active => Some(self.intro1.counter),
            2 if self.intro2.active => Some(self.intro2.counter),
            _ => None,
        }
    }

    /// `CarGateHit` -> opens the menu (`+0x1ec4 = 0`, `+0x1eb0 = 0`, `0xa22034 = 0`; `0x4bc80c`).
    pub fn open_pit(&mut self) {
        self.pit.open(&mut self.pit_car);
        self.pit_open_menu = true;
        self.autosaved_this_stop = false;
    }
}

/// What one frame of the branches decided.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[cfg(test)]
pub struct BranchOutput {
    /// The finished lap enters the best 6: the `Phase` goes to the name screen.
    pub open_name: bool,
    /// The opening is still running (after this frame).
    pub running_intro: bool,
}

/// One frame of the opening. `skip` = the key of the player (`[0x6ee0c1]`; only type 1 can be
/// skipped).
pub fn opening_step(r: &mut BranchesInRace, c: &mut Race, skip: bool) -> bool {
    match r.opening {
        1 if r.intro1.active => {
            r.intro1.brake_20ac = c.speaking_commentary_4b20ac;
            let cars = intro_cars(c);
            let nodes = in_from_race(c);
            let kind = r.session_kind;
            // `+0x26e4`: the view of the player (0/1/2), the one kept in `0x6eae38`.
            let view = c.player.view_26e4;
            let lines;
            let mut skipped = false;
            // The end of the opening in the 24 Hours sets `0x6c1a74` to 0 before the blind steps
            // (`0x40ddc0`).
            let mut free = kind == 5;
            {
                let mut fx = EffectsRealIntro::new(|| {
                    if std::mem::take(&mut free) && !c.player.released_start {
                        c.release_start();
                        c.player.count = 0;
                    }
                    c.blind_step();
                });
                fx.headlights = r.replay_effects.headlights.take();
                if skip_intro(&mut r.intro1, 1, skip, false, kind, view, &mut fx) {
                    skipped = true;
                } else {
                    intro1_step(&mut r.intro1, &cars, &nodes, kind, view, &mut fx);
                }
                r.replay_effects.headlights = fx.headlights.take();
                lines = std::mem::take(&mut fx.with_play);
            }
            c.stop_commentary |= skipped;
            // The opening ending on its own restores the volume (`0x40dff9`); skipping it with a
            // key (`0x451227` Enter/button) does not, as in the original.
            if !skipped && !r.intro1.active {
                r.volume_to_restore = true;
            }
            if !skipped {
                // `0x4515bf` and, with the opening finished in this frame, the 2nd block
                // (`0x4515d7`).
                c.opening_ai_drive();
                let mut fx = EffectsRealIntro::new(|| c.blind_step());
                raceframe_block_161(&mut r.intro1, kind, &mut fx);
            }
            c.requested_opening_lines.extend(lines);
            let i = &r.intro1.cam;
            r.opening_camera = Camera2 {
                pos: i.camera,
                axes: i.axes,
                published: i.published,
            };
            r.intro1.active
        }
        2 if r.intro2.active => {
            let car = &c.player.car;
            // `FUN_0040e430` uses the matrix and the translation of the body object (`+0x554`:
            // `+0xc..`, `+0x20`).
            let vehicle = Car2 {
                pos: car.pos,
                view_26e4: c.player.view_26e4,
                body: car.orient,
                trans: car.pos.map(|v| v >> 6),
                model_d4: r.model_d4.clamp(-0x8000, 0x7fff) as i16,
            };
            // The target of the return: the chase camera of the frame; without it (tests), the car.
            let cam_race = r.chase_camera.unwrap_or(Camera2 {
                pos: car.pos.map(|v| v >> 6),
                axes: car.orient,
                published: [0; 3],
            });
            let mut cam = r.opening_camera;
            let mut fx = EffectsIntro2Real {
                prologues: 0,
                headlights: r.replay_effects.headlights.take(),
                race_camera: cam_race,
            };
            intro2_step(&mut r.intro2, &vehicle, &mut cam, &mut fx);
            r.replay_effects.headlights = fx.headlights.take();
            r.opening_camera = cam;
            r.intro2.active
        }
        _ => false,
    }
}

/// `0x42d950` at the exit of the race: opens the name screen only if the BEST lap time of the
/// player enters.
pub fn request_name_in_output(r: &mut BranchesInRace, best: crate::laps::BestAndPartial) -> bool {
    if r.request_name_in_output {
        return false;
    }
    match best.0 {
        Some(t) if t > 0 => {
            r.request_name_in_output = true;
            request_name(r, t, best.1)
        }
        _ => false,
    }
}

/// The best lap that `0x42d950` compares: the one copied at the end
/// ([`BranchesInRace::best_in_end`]), or the current one.
pub fn player_best(r: &BranchesInRace, c: &Race) -> crate::laps::BestAndPartial {
    r.best_in_end.unwrap_or_else(|| c.player.laps.best_and_partial())
}

/// Reads the first `.rec` (0x300 B) that opens; without any, the 6 classes at zero.
pub fn load_rec(candidate: &[PathBuf]) -> [RecClass; 6] {
    for p in candidate {
        if let Ok(b) = std::fs::read(p) {
            if let Ok(a) = <[u8; REC_BYTES]>::try_from(b.as_slice()) {
                return read_rec(&a);
            }
        }
    }
    [RecClass::default(); 6]
}

/// Does `time` (best lap of the player's session) enter the best 6 of the class? Pure: only
/// compares.
pub fn enter_in_top6(r: &BranchesInRace, best: Option<u32>) -> bool {
    match (best, r.class) {
        (Some(t), Some(class)) if t > 0 => {
            let mut s = NameState::new();
            s.rec = load_rec(&r.reading_rec);
            open_name(&mut s, class, r.track, t)
        }
        _ => false,
    }
}

/// "Best 6 of the class". Returns whether `time` enters (and opens the screen).
pub fn request_name(r: &mut BranchesInRace, time: u32, partial: [u32; 2]) -> bool {
    let Some(class) = r.class.filter(|_| time != 0) else {
        return false;
    };
    let mut s = NameState::new();
    s.rec = load_rec(&r.reading_rec);
    if !open_name(&mut s, class, r.track, time) {
        return false;
    }
    [s.time_61c, s.time_620] = partial;
    // `0x42d950`: loads `0x4bd940` with the driver's name (`0x6eabd0`, 16 B) and sets `0x4bd950 =
    // strlen`.
    s.input.name = r.driver_name;
    s.input.name[MAX_NAME] = 0;
    s.input.length = s
        .input
        .name
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(MAX_NAME);
    r.name = Some(NameInTravel {
        state: s,
        fx: EffectsRealName::new(r.recording_rec.clone()),
        // `0x6c9f8c` = the CENTRE x of the viewport (320), `0x6c9f94`/`0x6c9f98` = height/width.
        screen: NameScreen {
            w: crate::race_hud::CX_640X480,
            h: 480,
            width_98: 640,
            mode_6eac28: i32::from(r.rec_base == 1),
            flag_6eae10: 1,
        },
    });
    true
}

/// One whole step of the branches, as the tests use it; in the game each part is called by the
/// frame.
#[cfg(test)]
pub fn branch_step_with(r: &mut BranchesInRace, c: &mut Race, skip: bool) -> BranchOutput {
    let intro = opening_step(r, c, skip);
    frame_visual_state(c, intro, &mut r.visual, &mut r.published);
    replays_step(&mut r.replays, &mut r.replay_car, &mut r.replay_effects);
    r.replay_effects.apply_pending(c);
    if !intro && r.pit_open_menu {
        let keys = r.pit_keys;
        // `race = true`: page 4 (repair) exists only in the race.
        menu_step(
            &mut r.pit,
            &keys,
            &mut r.pit_car,
            &mut r.pit_effects,
            r.session_kind,
            true,
        );
        if r.pit_car.closed_menu != 0 {
            r.pit_open_menu = false;
        }
    }
    r.frame += 1;
    BranchOutput {
        open_name: false,
        running_intro: intro,
    }
}

/// Like [`branch_step_with`], without a key.
#[cfg(test)]
pub fn branch_step(r: &mut BranchesInRace, c: &mut Race) {
    branch_step_with(r, c, false);
}

// ---- the name and the pit (Bevy) ----

/// Condition: the name screen of the record is in the `Phase`.
pub fn in_name(phase: Res<crate::menus::Phase>) -> bool {
    *phase == crate::menus::Phase::RecordName
}

/// The key -> the character of the set `A-Z0-9 ` (`0x6ee270`); the rest does not enter.
pub fn key_to_char(k: KeyCode) -> Option<u8> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    if let Some(i) = LETTERS.iter().position(|&x| x == k) {
        return Some(b'A' + i as u8);
    }
    if let Some(i) = DIGITS.iter().position(|&x| x == k) {
        return Some(b'0' + i as u8);
    }
    (k == Space).then_some(b' ')
}

/// Bevy system of `Phase::RecordName`: keys -> `NameState` and `name_branch`; the HUD draws the
/// pieces.
pub fn name_system(
    keys: Res<ButtonInput<KeyCode>>,
    branches: Option<ResMut<BranchesInRace>>,
    mut phase: ResMut<crate::menus::Phase>,
    mut open: Local<bool>,
) {
    let Some(mut r) = branches else {
        *phase = crate::menus::Phase::Race;
        return;
    };
    let Some(n) = r.name.as_mut() else {
        *open = false;
        *phase = crate::menus::Phase::Race;
        return;
    };
    for k in keys.get_just_pressed() {
        if *k == KeyCode::Backspace {
            clear_last(&mut n.state);
        } else if let Some(ch) = key_to_char(*k) {
            n.state.key = ch;
            n.state.new_key = true;
        }
    }
    n.fx.enter = keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter);
    n.fx.lines.clear();
    n.fx.drawing.clear();
    name_branch(&mut n.state, &n.screen, &mut n.fx);
    if !*open {
        *open = true;
        println!(
            "name screen: position {} | {} pieces of 0x40a780 | {}",
            n.state.input.position,
            n.fx.drawing.len(),
            n.fx.lines.join(" / ")
        );
    }
    if n.state.confirmed {
        println!("name screen: confirmed ({} .rec written)", n.fx.saved);
        r.name = None;
        *open = false;
        *phase = crate::menus::Phase::Race;
    }
}

/// Bevy system of the pit menu: passes the keys to `BranchesInRace`, which runs `menu_step` in the
/// frame.
pub fn pit_system(keys: Res<ButtonInput<KeyCode>>, branches: Option<ResMut<BranchesInRace>>) {
    let Some(mut r) = branches else {
        return;
    };
    r.pit_keys = PitKeys {
        esq: keys.pressed(KeyCode::ArrowLeft),
        dir: keys.pressed(KeyCode::ArrowRight),
        top: keys.pressed(KeyCode::ArrowUp),
        low: keys.pressed(KeyCode::ArrowDown),
        enter: keys.pressed(KeyCode::Enter),
    };
}

/// `LM24_SMOKE`: goes through the branches with synthetic data and prints one line.
pub fn smoke() {
    let mut r = BranchesInRace::new();
    r.replays.lap_state = 0;
    r.replays.lap_trigger = 1;
    replays_step(&mut r.replays, &mut r.replay_car, &mut r.replay_effects);
    let mut simulated = 0;
    let mut fx = EffectsRealIntro::new(|| simulated += 1);
    let skipped = skip_intro(&mut r.intro1, 1, true, false, 5, 0, &mut fx);
    let n161 = fx.simulations;
    let mut name = NameState::new();
    let enter = open_name(&mut name, 0, 1, 100);
    let mut menu = PitMenu::default();
    r.pit_car.driver = STOPPED_DRIVER;
    menu.sounds.tires = true;
    let mut fp = EffectsRealPit::default();
    menu_step(
        &mut menu,
        &PitKeys::default(),
        &mut r.pit_car,
        &mut fp,
        5,
        true,
    );
    println!(
        "BRANCHES OK replay_actions={} intro_skipped={} steps_161={} name_enters={} pit_sounds={}",
        r.replay_effects.actions.len(),
        skipped,
        n161,
        enter,
        fp.sounds.len()
    );
}

// ---- headlights ----

/// Intensity of the headlight when on (`car[+0x554]+0x100`, `0x40d420`/`0x402420`).
pub const INTENSITY_HEADLIGHT_ON: i32 = 200;
/// Intensity of the headlight when off.
pub const INTENSITY_HEADLIGHT_TURNED_OFF: i32 = 0;
/// Threshold of the player for the ambient light (`DAT_006fd79c < 0x1f`).
pub const LIGHT_HEADLIGHT_THRESHOLD_PLAYER: i32 = 0x1f;
/// `DAT_00706260 < 0x259` turns on; `> 600` turns off (AI).
pub const HEADLIGHT_706260_THRESHOLD: i32 = 0x259;
/// `_DAT_0049a6b0`: the fog `DAT_00a281c0 <= 0.5f` turns on.
pub const FOG_HEADLIGHT_THRESHOLD: f32 = 0.5;

/// `DAT_006fd79c` (`FUN_004669e0`): `base = round(0x4a92b0 * 0x4a25b4)` (computed by the caller),
/// `>>1` with rain, `>>2` with a storm.
pub fn environment_light(base: i32, time_0x6eae00: i32) -> i32 {
    let v = match time_0x6eae00 {
        1 => base >> 1,
        3 => base >> 2,
        _ => base,
    };
    v.max(4)
}

/// Values of `FUN_00465710(code)` (only with `0x6eae08 == 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeWeather {
    /// `0x6eae00`: 0 dry, 1 rain, 2 (`0x21`), 3 storm.
    pub v6eae00: i32,
    /// `0x6eae14` (wetness class 0..3).
    pub v6eae14: i32,
    /// `0x706268` (rain/wet).
    pub v706268: i32,
    /// `0x6fd856` (fog).
    pub v6fd856: i32,
}

/// The colour `(0x6fd976, 0x6fd975, 0x6fd974)` and the distance that `FUN_00465710` sets in the
/// codes with fog.
pub fn code_fog(code: i32) -> Option<([u8; 3], f32)> {
    match code {
        0x0c => Some(([200, 200, 210], 0.15)),
        0x20 => Some(([0x10; 3], 0.5)),
        0x21 => Some(([0x10; 3], 0.15)),
        _ => None,
    }
}

/// `0x6fd856 != 0`.
pub fn has_fog(f: &FrameBinding) -> bool {
    if crate::program_weather::not_written(f) {
        f.previous_weather.v6fd856
    } else if f.cfg.scale == 0 {
        f.code_co.and_then(code_fog).is_some()
    } else {
        f.weather.conditions.get(f.weather.current).is_some_and(|c| c.fog)
    }
}

/// `0x6eae00 == 3` (the sound of the rain). With the weather list `0x6eae00` does not change.
pub fn has_storm(f: &FrameBinding) -> bool {
    if f.cfg.scale != 0 || crate::program_weather::not_written(f) {
        return f.cfg.weather_6eae00 == 3;
    }
    f.code_co.and_then(code_weather).is_some_and(|c| c.v6eae00 == 3)
}

/// The fog of the frame (`SetFogColour`/`SetFogDistance`). With the weather list the colour follows
/// the day.
pub fn frame_fog(f: &FrameBinding, factor: f32) -> Option<([u8; 3], f32)> {
    if crate::program_weather::not_written(f) {
        let a = &f.previous_weather;
        return a.v6fd856.then_some(a.fog);
    }
    if f.cfg.scale == 0 {
        return f.code_co.and_then(code_fog);
    }
    let c = f.weather.conditions.get(f.weather.current).filter(|c| c.fog)?;
    let i = f.interpolated_time.as_ref();
    let color = i.and_then(|i| i.fog).map_or(c.color, |k| [k.r, k.g, k.b]);
    let dist = i.and_then(|i| i.distance).unwrap_or(c.distance);
    Some((color.map(|v| ((f32::from(v) - 16.0) * factor + 16.0) as u8), dist))
}

/// `(DAT_006eae14, DAT_00706268 != 0)` of the real weather of the frame, for the severity.
pub fn severity_weather(f: &FrameBinding, list_class: u8) -> (u8, bool) {
    let rain = frame_inputs(f).v706268 != 0;
    let class = if f.cfg.scale == 0 {
        f.code_co
            .and_then(code_weather)
            .map_or(list_class, |c| c.v6eae14 as u8)
    } else {
        list_class
    };
    (class, rain)
}

impl CodeWeather {
    /// `0x706260`: `0 -> 200`, `1 -> 250`, `2 -> 500`; class 3 does not write.
    pub fn v706260(&self) -> Option<i32> {
        match self.v6eae14 {
            0 => Some(200),
            1 => Some(0xfa),
            2 => Some(500),
            _ => None,
        }
    }
}

/// The table of `FUN_00465710` by code (`1..=0x21`). Outside it the function does not write.
pub fn code_weather(code: i32) -> Option<CodeWeather> {
    let (v6eae00, v6eae14, v706268, v6fd856) = match code {
        1..=0x0a => (0, 3, 0, 0),
        0x0b => (0, 3, 0, 0),
        0x0c => (0, 3, 0, 1),
        0x0d..=0x0f => (1, 2, 1, 0),
        0x10..=0x12 => (1, 1, 1, 0),
        0x13..=0x14 => (0, 3, 0, 0),
        0x15..=0x1a => (1, 2, 1, 0),
        0x1b..=0x1d => (3, 0, 1, 0),
        0x1e => (1, 1, 1, 0),
        0x1f => (1, 0, 1, 0),
        0x20 => (3, 0, 1, 1),
        0x21 => (2, 3, 0, 1),
        _ => return None,
    };
    Some(CodeWeather {
        v6eae00,
        v6eae14,
        v706268,
        v6fd856,
    })
}

/// Global inputs of the predicate. No default values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadlightInputs {
    /// `DAT_006fd79c` (0..255), see [`environment_light`].
    pub light: i32,
    /// `DAT_00706260`.
    pub v706260: i32,
    /// `DAT_00706268` (`!= 0` activates the branch of `706260`).
    pub v706268: i32,
    /// `DAT_006fd856` (`!= 0` activates the fog branch).
    pub v6fd856: i32,
    /// `DAT_00a281c0` (fog distance, float).
    pub fog: f32,
    /// `DAT_006eabf8`; if `!= 0` the headlights follow `v6c9f84`.
    pub v6eabf8: i32,
    /// `DAT_006c9f84`.
    pub v6c9f84: i32,
}

impl HeadlightInputs {
    /// The inputs that the app has: the light `0x6fd79c` is the `dark` of the clock (already
    /// shifted for rain and storm); the rest comes from the weather.
    pub fn from_app(light: i32, fog_on: bool, dist_fog: Option<f32>) -> Self {
        Self {
            light,
            v706260: 0,
            v706268: 0,
            v6fd856: fog_on as i32,
            fog: dist_fog.unwrap_or(f32::INFINITY),
            v6eabf8: 0,
            v6c9f84: 0,
        }
    }
    /// The common branch that turns on: `(706268 != 0 && 706260 < 0x259) || (6fd856 != 0 && fog <=
    /// 0.5)`.
    fn turn_on_per_environment(&self) -> bool {
        (self.v706268 != 0 && self.v706260 < HEADLIGHT_706260_THRESHOLD)
            || (self.v6fd856 != 0 && self.fog <= FOG_HEADLIGHT_THRESHOLD)
    }
}

/// `FUN_0040d420`: `Some(on)` of the player's headlight (always writes).
pub fn player_headlight(e: &HeadlightInputs) -> bool {
    if e.v6eabf8 != 0 {
        return e.v6c9f84 != 0;
    }
    e.light < LIGHT_HEADLIGHT_THRESHOLD_PLAYER || e.turn_on_per_environment()
}

/// `FUN_00402420` for an AI car: `Some(on)` if it writes, `None` if the hysteresis leaves the
/// headlight as it was.
pub fn ai_headlight(e: &HeadlightInputs, hysteresis: i32) -> Option<bool> {
    if e.v6eabf8 != 0 {
        return Some(e.v6c9f84 != 0);
    }
    let turn_off = hysteresis < e.light
        && (e.v706268 == 0 || e.v706260 > 600)
        && (e.v6fd856 == 0 || FOG_HEADLIGHT_THRESHOLD < e.fog);
    if turn_off {
        return Some(false);
    }
    if e.light < hysteresis || e.turn_on_per_environment() {
        return Some(true);
    }
    None
}

/// The pair `+0x1c3` (on) / `+0x100` (intensity 200/0) of the car node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CarHeadlight {
    pub on: bool,
    pub intensity: i32,
}

impl CarHeadlight {
    pub fn pose(&mut self, on: bool) {
        self.on = on;
        self.intensity = if on {
            INTENSITY_HEADLIGHT_ON
        } else {
            INTENSITY_HEADLIGHT_TURNED_OFF
        };
    }
}

/// Headlights of every car (index 0 = player) and the hysteresis `+0x21c8` of each one.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadlightState {
    pub inputs: HeadlightInputs,
    pub cars: Vec<CarHeadlight>,
    /// `car+0x21c8` per car (that of the player is not read).
    pub hysteresis: Vec<i32>,
    /// The lights key (action 7) in the previous step: `PlayerDrive` toggles on the edge.
    pub lights_before: bool,
}

/// The inputs of the headlights from the clock/weather of the frame (see
/// [`HeadlightInputs::from_app`]).
pub fn frame_inputs(f: &FrameBinding) -> HeadlightInputs {
    let cond = f.weather.conditions.get(f.weather.current);
    let fog = has_fog(f);
    let mut e = HeadlightInputs::from_app(
        f.clock.dark as i32,
        fog,
        frame_fog(f, 1.0).map(|n| n.1),
    );
    if f.cfg.scale == 0 {
        // `0x6eae08 == 0`: `FUN_00465710(code)`, `code` = index of the `.coN`. With class 3
        // `0x706260` is not written; outside `1..=0x21` neither is `0x706268`: the previous race's
        // values stay (`crate::program_weather`), and `0x706260` follows the frontend's `0x6eae14`
        // when it is 0..2.
        let a = &f.previous_weather;
        if let Some(c) = f.code_co.and_then(code_weather) {
            e.v706268 = c.v706268;
            e.v706260 = c.v706260().unwrap_or(a.v706260);
        } else if crate::program_weather::not_written(f) {
            e.v706268 = a.v706268;
            e.v706260 = f
                .cfg
                .rain_6eae14
                .and_then(|e14| crate::program_weather::density_from_6eae14(i32::from(e14)))
                .unwrap_or(a.v706260);
        }
        // `FUN_0040d420`/`FUN_00402420`: with `0x6eabf8 != 0` the headlights follow `0x6c9f84`.
        e.v6eabf8 = f.code_co.unwrap_or(0);
        e.v6c9f84 = i32::from((5..=0x21).contains(&e.v6eabf8));
    } else if let Some(c) = cond {
        // Weather list (`FUN_0048f5c0`): `0x706268` = byte +0, `0x706260` = integer +0x10.
        e.v706268 = c.rain as i32;
        e.v706260 = f.interpolated_time.as_ref().map_or(c.density, |i| i.density);
    }
    e
}

impl HeadlightState {
    /// The start of the openings: `FUN_0040d420` (player) + `FUN_00402420` (AI).
    pub fn prologue(&mut self) {
        self.player_step();
        self.step_ai();
    }
    /// The headlights off for each car, with each one's `car+0x21c8` (player first).
    pub fn new(inputs: HeadlightInputs, hysteresis: Vec<i32>) -> Self {
        Self {
            inputs,
            cars: vec![CarHeadlight::default(); hysteresis.len()],
            hysteresis,
            lights_before: false,
        }
    }
    /// `PlayerDrive` (`0x439484`): pressing the lights control toggles `+0x1c3` (`+0x100` = 200/0).
    pub fn lights_key(&mut self, pressed: bool) -> bool {
        let flank = pressed && !self.lights_before;
        self.lights_before = pressed;
        if flank {
            if let Some(c) = self.cars.first_mut() {
                let new = !c.on;
                c.pose(new);
                return true;
            }
        }
        false
    }
    /// `[0x6c15d0]` = `FUN_0040d420`.
    pub fn player_step(&mut self) {
        if let Some(c) = self.cars.first_mut() {
            c.pose(player_headlight(&self.inputs));
        }
    }
    /// `[0x4bc7dc]` = `FUN_00402420`: everyone except the player.
    pub fn step_ai(&mut self) {
        let e = self.inputs;
        for (c, h) in self.cars.iter_mut().zip(&self.hysteresis).skip(1) {
            if let Some(l) = ai_headlight(&e, *h) {
                c.pose(l);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::TrackPath;
    use lm24_data::car_sim::CarConfig;
    use lm24_data::cos::{cos_of_sin_exact, sin_exact_q12, CosFile, ENTRIES};
    use lm24_engine::car::PoseParameters;
    use lm24_engine::ai::{No, NODE_WITHOUT_LIMIT};
    use lm24_engine::ground::{Plane, GroundTriangle};

    fn classified_by_table(c: &mut Race) {
        let n = c.n_in_table();
        c.standings.table_4bd998 = std::iter::once(None).chain((0..n).map(Some)).collect();
    }

    fn race(how_many: usize) -> Race {
        let q12 = [0i16, 4096, 0, 0];
        let plane = Plane::da_q12(q12);
        let tri = |vertices: [[f32; 3]; 3]| GroundTriangle {
            vertices,
            indices: [0, 1, 2],
            plane,
            plane_q12: q12,
            material: 0,
            material_code: 0,
            local: None,
            flags: 0,
            face: 0,
            face_node: 0,
        };
        let ground = vec![
            tri([
                [-20000.0, 0.0, -20000.0],
                [-20000.0, 0.0, 20000.0],
                [20000.0, 0.0, 20000.0],
            ]),
            tri([
                [-20000.0, 0.0, -20000.0],
                [20000.0, 0.0, 20000.0],
                [20000.0, 0.0, -20000.0],
            ]),
        ];
        let u = crate::simulation::WORLD_UNITS_PER_POS;
        let radius = 12.0f32;
        let point = |i: usize| {
            let a = 2.0 * std::f32::consts::PI * i as f32 / 24.0;
            [radius * a.cos(), 0.0, radius * a.sin()]
        };
        let nodes: Vec<No> = (0..24)
            .map(|i| {
                let (p, q) = (point(i), point((i + 1) % 24));
                let ang =
                    lm24_engine::ai::heading(((q[0] - p[0]) * u) as i32, ((q[2] - p[2]) * u) as i32);
                No::simple(
                    [(p[0] * u) as i32, 0, (p[2] * u) as i32],
                    ang,
                    NODE_WITHOUT_LIMIT,
                )
            })
            .collect();
        let mut cfg = CarConfig::default();
        cfg.wheel_air_factor = 0x4000;
        cfg.recovery_base = -0x400_000;
        let trig = CosFile {
            sin: (0..ENTRIES).map(sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos_of_sin_exact).collect(),
        };
        let mut c = Race::from_pieces(
            ground,
            vec![
                [-26, 55, 150],
                [26, 55, 150],
                [-26, 55, -150],
                [26, 55, -150],
            ],
            PoseParameters::default(),
            cfg,
            trig,
            TrackPath::from_nodes(nodes),
            [0.0, 0.0, radius],
            [0.0, 0.0, radius],
            0.0,
            [-1.0, 0.0],
            how_many,
        );
        c.player.input.device = lm24_engine::input::Device::new();
        c.player
            .input
            .device
            .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
        c.release_start();
        c
    }

    #[test]
    fn int04_visual_state_before_render_only_with_finished_intro() {
        let mut c = race(2);
        for _ in 0..30 {
            c.one_step();
        }
        let (mut v, mut p) = (Vec::new(), FrameVisual::default());
        assert!(!frame_visual_state(&c, true, &mut v, &mut p));
        assert_eq!(p.frame, 0);
        assert!(frame_visual_state(&c, false, &mut v, &mut p));
        assert_eq!(p.frame, c.steps as i64);
        assert_eq!(v.len(), 2);
        let vel = c.player.car.vel;
        assert_eq!(v[0].unwrap().body_96, visual_steering_wheel(vel));
    }

    #[test]
    fn int04_skip_intro_kind_5_runs_real_engine_161_steps() {
        let mut c = race(2);
        let mut i = Intro1::new();
        {
            let mut fx = EffectsRealIntro::new(|| c.one_step());
            assert!(skip_intro(&mut i, 1, true, false, 5, 0, &mut fx));
            assert_eq!(fx.simulations, 161);
            assert_eq!(fx.last_color, Some(0x4400_0000));
            assert_eq!(fx.with_stop, 1);
        }
        assert_eq!(c.steps, 161);
        assert!(!i.active);
        assert_eq!(i.frame, -161);
    }

    #[test]
    fn int04_intro1_with_cars_is_in_real() {
        let mut c = race(3);
        assert!(intro_cars(&c).is_empty(), "without a classification there is no 4bd99c list");
        classified_by_table(&mut c);
        let (cars, nodes) = (intro_cars(&c), in_from_race(&c));
        assert_eq!((cars.len(), nodes.len()), (3, 24));
        let mut i = Intro1::new();
        let mut fx = EffectsRealIntro::new(|| {});
        intro1_step(&mut i, &cars, &nodes, 5, 0, &mut fx);
        assert_eq!(fx.prologues, 1);
        assert!(!i.first);
    }

    #[test]
    fn int04_intro2_inherits_race_camera_without_play_in_published() {
        let c = race(1);
        let mut i = Intro2::pattern(700);
        let mut cam = Camera2 {
            published: [7, 8, 9],
            ..Default::default()
        };
        let cam_race = Camera2 {
            pos: [11, 22, 33],
            axes: [0, 0x1000, 0, 0x1000, 0, 0, 0, 0, 0x1000],
            published: [1, 2, 3],
        };
        let mut fx = EffectsIntro2Real {
            prologues: 0,
            headlights: None,
            race_camera: cam_race,
        };
        let car = Car2 {
            pos: c.player.car.pos,
            ..Default::default()
        };
        intro2_step(&mut i, &car, &mut cam, &mut fx);
        assert_eq!(fx.prologues, 1);
        assert_eq!(i.kept_pos, [11, 22, 33]);
        assert_eq!(i.kept_axes, cam_race.axes);
        assert_ne!(cam.published, [1, 2, 3]);
        assert!(!i.first);
    }

    #[test]
    fn int04_strict_record_without_empty_sentinel() {
        let mut c = RecClass::default();
        c.times = [100, 200, 300, 400, 500, 600];
        assert_eq!(position_in_record(&c, 200), 3);
        assert_eq!(position_in_record(&c, 99), 1);
        assert_eq!(position_in_record(&c, 600), -1);
        c.times[5] = 0;
        assert_eq!(position_in_record(&c, 550), -1);
        assert_eq!(position_in_record(&c, 499), 5);
        assert_eq!(position_in_record(&RecClass::default(), 1), -1);
    }

    #[test]
    fn int04_build_creates_block_and_headlights_has_name() {
        let mut fx = EffectsRealReplay::default();
        fx.build(ReplayTarget::Race);
        assert!(fx.block(ReplayTarget::Race).is_some());
        fx.callback_4bc7dc();
        fx.callback_6c15d0();
        assert_eq!(
            fx.actions[1..],
            [
                ReplayAction::HeadlightsAllMinusPlayer,
                ReplayAction::PlayerHeadlights
            ]
        );
    }

    fn ent(light: i32) -> HeadlightInputs {
        HeadlightInputs {
            light,
            v706260: 1000,
            v706268: 0,
            v6fd856: 0,
            fog: 1.0,
            v6eabf8: 0,
            v6c9f84: 0,
        }
    }

    #[test]
    fn int04_light_environment_rain_storm_is_minimum() {
        assert_eq!(environment_light(200, 0), 200);
        assert_eq!(environment_light(200, 1), 100);
        assert_eq!(environment_light(200, 3), 50);
        assert_eq!(environment_light(200, 2), 200);
        assert_eq!(environment_light(10, 3), 4);
        assert_eq!(environment_light(0, 0), 4);
    }

    #[test]
    fn player_int04_headlight_per_branch() {
        assert!(!player_headlight(&ent(0x1f)));
        assert!(player_headlight(&ent(0x1e)));
        let mut e = ent(100);
        e.v706268 = 1;
        e.v706260 = 0x258;
        assert!(player_headlight(&e));
        e.v706260 = 0x259;
        assert!(!player_headlight(&e));
        let mut e = ent(100);
        e.v6fd856 = 1;
        e.fog = 0.5;
        assert!(player_headlight(&e));
        e.fog = 0.51;
        assert!(!player_headlight(&e));
        let mut e = ent(0);
        e.v6eabf8 = 1;
        assert!(!player_headlight(&e));
        e.v6c9f84 = 7;
        assert!(player_headlight(&e));
    }

    #[test]
    fn ai_hysteresis_int04_headlight_per_branch() {
        assert_eq!(ai_headlight(&ent(40), 30), Some(false));
        assert_eq!(ai_headlight(&ent(20), 30), Some(true));
        assert_eq!(ai_headlight(&ent(30), 30), None);
        let mut e = ent(40);
        e.v706268 = 1;
        e.v706260 = 600;
        assert_eq!(ai_headlight(&e, 30), Some(true));
        e.v706260 = 601;
        assert_eq!(ai_headlight(&e, 30), Some(false));
        let mut e = ent(40);
        e.v6fd856 = 1;
        e.fog = 0.4;
        assert_eq!(ai_headlight(&e, 30), Some(true));
        e.fog = 0.6;
        assert_eq!(ai_headlight(&e, 30), Some(false));
        // 6eabf8
        let mut e = ent(40);
        e.v6eabf8 = 1;
        assert_eq!(ai_headlight(&e, 30), Some(false));
        e.v6c9f84 = 1;
        assert_eq!(ai_headlight(&e, 30), Some(true));
    }

    #[test]
    fn int04_hysteresis_and_headlight_state() {
        let mut f = HeadlightState::new(ent(20), vec![0, 30, 59, 10]);
        f.step_ai();
        assert_eq!(f.cars[0], CarHeadlight::default());
        assert_eq!(
            f.cars[1],
            CarHeadlight {
                on: true,
                intensity: 200
            }
        );
        assert_eq!(f.cars[2].intensity, 200);
        assert_eq!(
            f.cars[3],
            CarHeadlight {
                on: false,
                intensity: 0
            }
        );
        f.player_step();
        assert_eq!(
            f.cars[0],
            CarHeadlight {
                on: true,
                intensity: 200
            }
        );
    }

    #[test]
    fn lights_key_alternates_player_headlight_in_flank() {
        let mut f = HeadlightState::new(ent(0x1f), vec![30, 30]);
        f.player_step();
        assert!(!f.cars[0].on);
        assert!(f.lights_key(true));
        assert!(f.cars[0].on && f.cars[0].intensity == INTENSITY_HEADLIGHT_ON);
        assert!(!f.lights_key(true), "held down, it does not repeat");
        assert!(f.cars[0].on);
        f.lights_key(false);
        assert!(f.lights_key(true));
        assert!(!f.cars[0].on && f.cars[0].intensity == 0);
        assert!(!f.cars[1].on, "only the player");
    }

    #[test]
    fn keyboard_arrow_top_loads_lights_action() {
        use lm24_engine::input::{Device, InputState, Mapping};
        let mut e = InputState::new(Mapping::keyboard());
        assert!(!e.loaded_action(7) && !e.loaded_action(8));
        let mut d = Device::new();
        d.load_key(0xc8);
        e.device = d;
        assert!(e.loaded_action(7) && !e.loaded_action(8));
        let mut d = Device::new();
        d.load_key(0xd0);
        e.device = d;
        assert!(e.loaded_action(8), "down arrow = look back");
    }

    #[test]
    fn int04_callbacks_without_inputs_only_log() {
        let mut fx = EffectsRealReplay::default();
        fx.callback_6c15d0();
        assert!(fx.headlights.is_none());
        fx.headlights = Some(HeadlightState::new(ent(0), vec![30, 30]));
        fx.callback_6c15d0();
        fx.callback_4bc7dc();
        let f = fx.headlights.unwrap();
        assert!(f.cars[0].on && f.cars[1].on);
    }

    #[test]
    fn int04_start_headlights_keeps_variant_hysteresis_and_refresh_replaces_it() {
        let mut r = BranchesInRace::new();
        r.start_headlights(ent(100), vec![0, 31, 45, 59, 30]);
        let f = r.replay_effects.headlights.as_ref().unwrap();
        assert_eq!(f.cars.len(), 5);
        assert_eq!(f.hysteresis, vec![0, 31, 45, 59, 30]);
        assert_eq!(r.car_headlight(0), Some(CarHeadlight::default()));
        assert_eq!(r.car_headlight(9), None);
        // The restart draws again in the variant: the frame refresh brings the new ones.
        r.update_headlights(ent(100), &[0, 40, 41, 42, 43]);
        assert_eq!(r.replay_effects.headlights.as_ref().unwrap().hysteresis, vec![0, 40, 41, 42, 43]);
    }

    #[test]
    fn app_int04_inputs_use_clock_and_weather_without_estimate_rest() {
        use crate::frame::{Weather, Condition};
        use crate::frame_link::{FrameConfig, FrameBinding};
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.clock.dark = 20;
        let e = frame_inputs(&l);
        assert_eq!(e.light, 20);
        assert_eq!((e.v706260, e.v706268, e.v6eabf8, e.v6c9f84), (0, 0, 0, 0));
        assert_eq!(e.v6fd856, 0);
        assert!(e.fog.is_infinite());
        l.weather.conditions.push(Condition {
            rain: false,
            fog: true,
            lightning: false,
            distance: 0.4,
            color: [0; 3],
            density: 0,
        });
        l.weather.current = 0;
        l.cfg.scale = 300;
        let e = frame_inputs(&l);
        assert_eq!((e.v6fd856, e.fog), (1, 0.4));
    }

    #[test]
    fn code_int04_weather_matches_with_fun_00465710() {
        assert_eq!(code_weather(0), None);
        assert_eq!(code_weather(0x22), None);
        for c in 1..=0x0c {
            assert_eq!(code_weather(c).unwrap().v706268, 0, "{c}");
        }
        assert_eq!(code_weather(0x0c).unwrap().v6fd856, 1);
        let wet = (1..=0x21)
            .filter(|&c| code_weather(c).unwrap().v706268 == 1)
            .count();
        assert_eq!(wet, 18);
        assert_eq!(code_weather(0x0d).unwrap().v706260(), Some(500));
        assert_eq!(code_weather(0x10).unwrap().v706260(), Some(250));
        assert_eq!(code_weather(0x1b).unwrap().v706260(), Some(200));
        assert_eq!(code_weather(0x1e).unwrap().v6eae14, 1);
        assert_eq!(code_weather(0x1f).unwrap().v6eae14, 0);
        assert_eq!(code_weather(0x21).unwrap().v706260(), None);
        assert_eq!(code_weather(0x20).unwrap().v6eae00, 3);
    }

    #[test]
    fn frame_int04_inputs_use_co_code_or_list() {
        use crate::frame::{Weather, Condition};
        use crate::frame_link::{FrameConfig, FrameBinding};
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.code_co = Some(0x0d);
        let e = frame_inputs(&l);
        assert_eq!((e.v706268, e.v706260), (1, 500));
        assert!(player_headlight(&e));
        l.code_co = Some(1);
        assert_eq!(frame_inputs(&l).v706268, 0);
        for (k, v) in [(2, false), (4, false), (5, true), (0x14, true), (0x21, true)] {
            l.code_co = Some(k);
            assert_eq!(player_headlight(&frame_inputs(&l)), v, "{k}");
        }
        l.cfg.scale = 1;
        l.weather.conditions.push(Condition {
            rain: true,
            fog: false,
            lightning: false,
            distance: 1.0,
            color: [0; 3],
            density: 220,
        });
        l.weather.current = 0;
        let e = frame_inputs(&l);
        assert_eq!((e.v706268, e.v706260), (1, 220));
    }

    #[test]
    fn race_int04_state_3_lights_player_headlights_and_from_ai() {
        let mut r = BranchesInRace::new();
        r.start_headlights(ent(10), vec![0, 30, 30]);
        r.replays.race_state = 3;
        replays_step(&mut r.replays, &mut r.replay_car, &mut r.replay_effects);
        for i in 0..3 {
            assert_eq!(
                r.car_headlight(i),
                Some(CarHeadlight {
                    on: true,
                    intensity: 200
                })
            );
        }
        r.update_headlights(ent(200), &[0, 30, 30]);
        r.replays.race_state = 3;
        replays_step(&mut r.replays, &mut r.replay_car, &mut r.replay_effects);
        for i in 0..3 {
            assert_eq!(r.car_headlight(i).unwrap().intensity, 0);
        }
    }

    #[test]
    fn intro_int04_prologue_puts_headlights_and_returns_state() {
        let mut r = BranchesInRace::new();
        r.start_headlights(ent(5), vec![0, 30, 30]);
        let mut fx = EffectsIntro2Real {
            prologues: 0,
            headlights: r.replay_effects.headlights.take(),
            race_camera: Camera2::default(),
        };
        fx.prologue();
        assert_eq!(fx.prologues, 1);
        let f = fx.headlights.unwrap();
        assert!(f.cars.iter().all(|c| c.on && c.intensity == 200));
        let mut fx1 = EffectsRealIntro::new(|| {});
        fx1.headlights = Some(f);
        fx1.headlights.as_mut().unwrap().inputs = ent(250);
        fx1.prologue();
        assert!(fx1.headlights.unwrap().cars.iter().skip(1).all(|c| !c.on));
    }

    #[test]
    fn lap_int04_replay_builds_and_race_le() {
        let mut r = Replays::default();
        let mut car = ReplayCar::default();
        let mut fx = EffectsRealReplay::default();
        r.lap_state = 0;
        r.lap_trigger = 1;
        replays_step(&mut r, &mut car, &mut fx);
        assert_eq!(fx.actions, vec![ReplayAction::Build(ReplayTarget::Lap(0))]);
        assert_eq!(r.lap_state, 1);
        assert_eq!(r.laps[0].total, MAX_FRAMES_REPLAY);
        r.race_state = 3;
        replays_step(&mut r, &mut car, &mut fx);
        assert_eq!(car.state_26e4, 3);
        assert!(fx.actions.contains(&ReplayAction::Read(ReplayTarget::Race)));
        assert!(fx.actions.contains(&ReplayAction::Viewport));
    }

    #[test]
    fn record_int04_name_inserts_saves_and_reads_rec() {
        let dir = std::env::temp_dir().join("lm24_rec_test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("t.rec");
        let mut s = NameState::new();
        s.rec[2].times = [100, 200, 300, 0, 0, 0];
        assert!(open_name(&mut s, 2, 3, 150));
        assert_eq!(s.input.position, 2);
        assert!(!open_name(&mut NameState::new(), 0, 1, 0));
        let mut fx = EffectsRealName::new(Some(path.clone()));
        for ch in *b"AB1" {
            s.key = ch;
            s.new_key = true;
            assert!(!input_step(&mut s, &mut fx));
        }
        s.key = b'#';
        s.new_key = true;
        input_step(&mut s, &mut fx);
        assert_eq!(s.input.length, 3);
        fx.enter = true;
        assert!(input_step(&mut s, &mut fx));
        assert!(s.confirmed && !s.replay_mode);
        assert_eq!((fx.saved, fx.end), (1, 1));
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(bytes.len(), REC_BYTES);
        let read = read_rec(&bytes.try_into().unwrap());
        assert_eq!(read[2].times[..4], [100, 150, 200, 300]);
        assert_eq!(&read[2].names[1][..4], b"AB1\0");
    }

    #[test]
    fn int04_pit_sounds_only_stopped_is_pages_5_6_without_action() {
        let mut m = PitMenu::default();
        let mut car = PitCar::default();
        let mut fx = EffectsRealPit::default();
        m.sounds.tires = true;
        m.sounds.bips = 2;
        menu_step(&mut m, &PitKeys::default(), &mut car, &mut fx, 5, true);
        assert!(fx.sounds.is_empty());
        car.driver = STOPPED_DRIVER;
        menu_step(&mut m, &PitKeys::default(), &mut car, &mut fx, 5, true);
        assert_eq!(fx.sounds, vec![0x34, 0x33]);
        for p in 5..7 {
            assert!(m.pages[p].items.iter().all(|i| i.c == PitAction::Nothing));
        }
    }

    #[test]
    fn car_int04_snapshot_photographs_and_restores() {
        let mut c = race(3);
        let mut b = ReplayBlock::new();
        b.photograph(&c);
        assert_eq!(b.cars.len(), 3);
        let before = c.player.car.pos;
        c.player.car.pos[0] += 12345;
        c.ai[0].car.pos[2] -= 777;
        assert_eq!(b.restore(&mut c), 3);
        assert_eq!(c.player.car.pos, before);
        assert_eq!(b.cars[1], c.ai[0].car);
    }

    #[test]
    fn branch_int04_step_builds_and_reads_snapshot() {
        let mut c = race(2);
        let mut r = BranchesInRace::new();
        r.replay_effects.build(ReplayTarget::Lap(0));
        branch_step(&mut r, &mut c);
        let kept = c.player.car.pos;
        c.player.car.pos[1] += 99;
        r.replay_effects.read(ReplayTarget::Lap(0));
        branch_step(&mut r, &mut c);
        assert_eq!(c.player.car.pos, kept);
        assert_eq!(r.visual.len(), 2);
    }

    fn session() -> RaceSession {
        RaceSession {
            session_kind: 5,
            track: 2,
            driver_name: [0; 16],
            rec_base: 0,
            rec_class: Some(0),
        }
    }

    #[test]
    fn intro_int06_node_and_engine_node() {
        let mut c = race(2);
        c.player.car.node = 5;
        c.ai[0].car.node = 24 + 7; // with wrap
        classified_by_table(&mut c);
        let k = intro_cars(&c);
        let in_of = |ci: usize| (0..k.len()).find(|&j| c.list_4bd99c_car(j) == Some(ci)).map(|j| k[j].node);
        assert_eq!((in_of(0), in_of(1)), (Some(5), Some(7)));
    }

    #[test]
    fn int06_intro1_by_branch_step_finishes_and_runs_block_161() {
        let mut c = race(3);
        classified_by_table(&mut c);
        let mut r = BranchesInRace::new();
        r.start(session(), 1);
        assert!(r.running_intro());
        let mut frames = 0;
        while r.running_intro() && frames < 100_000 {
            let s = branch_step_with(&mut r, &mut c, false);
            assert_eq!(s.running_intro, r.running_intro());
            frames += 1;
        }
        assert!(!r.running_intro(), "opening 1 did not finish in {frames}");
        assert!(c.steps >= 161, "type 5: the block of 161 steps");
        assert_ne!(r.opening_camera.pos, [0, 0, 0]);
    }

    #[test]
    fn int06_skip_opening_1_with_key_runs_161_steps() {
        let mut c = race(2);
        let mut r = BranchesInRace::new();
        r.start(session(), 1);
        let s = branch_step_with(&mut r, &mut c, true);
        assert!(!s.running_intro);
        assert_eq!(c.steps, 161);
        let mut c = race(1);
        let mut r = BranchesInRace::new();
        r.start(session(), 0);
        branch_step_with(&mut r, &mut c, true);
        assert_eq!(c.steps, 0);
    }

    #[test]
    fn int06_intro2_by_branches_orbit_step_and_returns() {
        let mut c = race(2);
        let mut r = BranchesInRace::new();
        r.start(session(), 2);
        let mut frames = 0;
        let mut published = false;
        while r.running_intro() && frames < 1000 {
            branch_step_with(&mut r, &mut c, false);
            published |= r.opening_camera.published != [0; 3];
            frames += 1;
        }
        assert!(!r.running_intro());
        assert!(published, "the orbit publishes the camera");
        assert!((60..=100).contains(&frames), "60 + return, gave {frames}");
        assert_eq!(c.steps, 0, "opening 2 does not simulate (only 1 has DoRevs/161)");
    }

    #[test]
    fn restart_lap_arm_practice_orbit() {
        let mut c = race(2);
        let mut r = BranchesInRace::new();
        r.start(session(), 2);
        while r.running_intro() {
            branch_step_with(&mut r, &mut c, false);
        }
        r.restart_opening();
        assert!(r.running_intro());
        assert_eq!(r.restarts, 1);
        assert_eq!(r.opening_camera(), None, "the camera of the previous opening does not stay");
        let mut frames = 0;
        while r.running_intro() && frames < 1000 {
            branch_step_with(&mut r, &mut c, false);
            frames += 1;
        }
        assert!((60..=100).contains(&frames), "the whole orbit again, gave {frames}");
        let mut without = BranchesInRace::new();
        without.start(session(), 0);
        without.restart_opening();
        assert!(!without.running_intro());
        assert_eq!(without.restarts, 0);
    }

    #[test]
    fn view_follows_practice_orbit_and_flag_some_to_59() {
        let mut c = race(1);
        let mut r = BranchesInRace::new();
        r.start(RaceSession { session_kind: 0, ..session() }, opening_kind(0));
        assert_eq!(r.opening, 2, "Practice uses the orbit");
        assert_eq!(r.opening_focal(), None, "the orbit keeps the focal length of the race");
        let mut grid = BranchesInRace::new();
        grid.start(RaceSession { session_kind: 3, ..session() }, 1);
        assert_eq!(grid.opening_focal(), Some(2048.0));
        let car = bevy::math::Vec3::from(c.player.world_position());
        let mut with_flag = 0;
        let mut frames = 0;
        let mut azimuths = Vec::new();
        while r.running_intro() && frames < 1000 {
            branch_step_with(&mut r, &mut c, false);
            frames += 1;
            if r.opening_counter().is_some_and(crate::race_intro::flag_in_counter) {
                with_flag += 1;
            }
            let Some(cam) = r.opening_camera() else { continue };
            let (focus, dist, el, az) = crate::frame_binding::opening_view(&cam).unwrap();
            let pos = focus
                + bevy::math::Vec3::new(az.cos() * el.cos(), el.sin(), az.sin() * el.cos()) * dist;
            let to_car = (car - pos).normalize();
            let look = (focus - pos).normalize();
            if r.intro2.counter >= 0 {
                assert!(
                    look.dot(to_car) > 0.99,
                    "frame {frames}: the orbit looks at the car ({look:?} vs {to_car:?})"
                );
                azimuths.push(az);
            }
        }
        println!("orbit: {frames} frames, flag {with_flag}, az {:?}..{:?}",
            azimuths.first(), azimuths.last());
        assert!(!r.running_intro());
        assert_eq!(with_flag, 59, "the flag goes away when the counter reaches 0");
        assert!(r.opening_camera().is_none(), "once finished, the view goes back to the chase");
    }

    fn test_rec(dir: &std::path::Path) -> PathBuf {
        let _ = std::fs::create_dir_all(dir);
        let mut b = vec![0u8; REC_BYTES];
        for i in 0..6 {
            b[i * 4..i * 4 + 4].copy_from_slice(&(1000u32 * (i as u32 + 1)).to_le_bytes());
        }
        let p = dir.join("leitura.rec");
        std::fs::write(&p, b).unwrap();
        p
    }

    fn branches_with_lap(dir: &std::path::Path, c: &mut Race) -> BranchesInRace {
        let mut r = BranchesInRace::new();
        r.start(session(), 0);
        r.reading_rec = vec![test_rec(dir)];
        r.recording_rec = Some(dir.join("Records").join("gravado.rec"));
        c.steps = 300;
        c.player.laps.counted_laps = 1;
        c.player.laps.best_lap = Some(300);
        c.player.laps.best_partial = [100, 200];
        r
    }

    #[test]
    fn int06_lap_in_best_6_opens_name_and_slow_lap_no() {
        let dir = std::env::temp_dir().join("lm24_lap");
        let mut c = race(1);
        let mut r = branches_with_lap(&dir, &mut c);
        let s = branch_step_with(&mut r, &mut c, false);
        assert!(!s.open_name);
        assert!(r.name.is_none());
        assert!(request_name_in_output(&mut r, c.player.laps.best_and_partial()));
        let n = r.name.as_ref().unwrap();
        assert_eq!((n.state.input.position, n.state.time), (1, 300));
        assert_eq!((n.state.time_61c, n.state.time_620), (100, 200));
        r.name = None;
        r.request_name_in_output = false;
        assert!(!request_name_in_output(&mut r, (Some(9999), [0; 2])));
        assert!(r.name.is_none());
        r.request_name_in_output = false;
        assert!(!request_name_in_output(&mut r, (None, [0; 2])));
        assert!(r.name.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn int06_app_bevy_name_writes_saves_rec_and_lap_race() {
        use crate::menus::Phase;
        let dir = std::env::temp_dir().join("lm24_name");
        let mut c = race(1);
        let mut r = branches_with_lap(&dir, &mut c);
        assert!(!branch_step_with(&mut r, &mut c, false).open_name);
        assert!(r.name.is_none());
        assert!(request_name_in_output(&mut r, c.player.laps.best_and_partial()));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Phase::RecordName)
            .insert_resource(r)
            .add_systems(Update, name_system.run_if(in_name));
        for k in [KeyCode::KeyA, KeyCode::KeyB, KeyCode::Enter] {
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
            if k != KeyCode::Enter {
                assert_eq!(*app.world().resource::<Phase>(), Phase::RecordName);
            }
        }
        assert_eq!(*app.world().resource::<Phase>(), Phase::Race);
        assert!(app.world().resource::<BranchesInRace>().name.is_none());
        let rec = load_rec(&[dir.join("Records").join("gravado.rec")]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rec[0].times[..2], [300, 1000]);
        assert_eq!(&rec[0].names[0][..3], b"AB\0");
    }

    #[test]
    fn name_screen_uses_block_and_session_base() {
        let mut r = BranchesInRace::new();
        r.start(
            RaceSession {
                rec_base: 1,
                rec_class: Some(3),
                ..session()
            },
            0,
        );
        assert_eq!((r.class, r.rec_base), (Some(3), 1));
        for (base, pair) in [(1, (1, 1)), (0, (0, 1))] {
            let dir = std::env::temp_dir().join(format!("lm24_base_{base}"));
            let mut c = race(1);
            let mut r = branches_with_lap(&dir, &mut c);
            r.rec_base = base;
            assert!(request_name_in_output(&mut r, c.player.laps.best_and_partial()));
            let e = &r.name.as_ref().unwrap().screen;
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!((e.mode_6eac28, e.flag_6eae10), pair, "base {base}");
        }
    }

    #[test]
    fn name_screen_and_draw_name_entry_inside_screen() {
        use NameDrawing as D;
        let dir = std::env::temp_dir().join("lm24_name_orbit");
        let mut c = race(1);
        let mut r = branches_with_lap(&dir, &mut c);
        assert!(request_name_in_output(&mut r, c.player.laps.best_and_partial()));
        let n = r.name.as_mut().unwrap();
        name_branch(&mut n.state, &n.screen, &mut n.fx);
        let d = &n.fx.drawing;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(d.first(), Some(&D::Strip { y: 0 }));
        assert_eq!(d.last(), Some(&D::Strip { y: 480 - 0x32 }));
        assert!(d.contains(&D::Sprite { record: LEFT_SPRITE, x: 0x11, y: 5 }));
        assert!(d.contains(&D::Sprite { record: RIGHT_SPRITE, x: 640 - 0x39, y: 5 }));
        assert!(d.contains(&D::Panel { id: 0x2b, x: 134, y: 270, w: 0x174, h: 0x1e }));
        let panels: Vec<_> = d
            .iter()
            .filter_map(|p| match p {
                D::Panel { id, x, y, w, h } => Some((*id, *x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        assert_eq!(panels.len(), 7);
        assert_eq!(panels[1], (0x2b, 134, 302, 0x174, 0x14));
        assert!(panels[2..].iter().all(|p| p.0 == 0x29));
        for (_, x, y, w, h) in &panels {
            assert!(*x >= 0 && x + w <= 640 && *y >= 0 && y + h <= 480 - 0x32);
        }
        assert!(d.iter().any(|p| matches!(p,
            D::Text { x: 140, y: 303, color: (0xff, 0xff, 0), text } if text.starts_with("1 "))));
        assert!(d.contains(&D::Time { x: 500, y: 303, ticks: 300, color: (0xff, 0xff, 0) }));
        let centered: Vec<_> = d
            .iter()
            .filter_map(|p| match p {
                D::Centered { y, text, .. } => Some((*y, text.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(centered[0], (0, NEW_RECORD_TEXT));
        assert_eq!(centered[1].0, 0x16);
        assert!(NAMES_70EC10.contains(&centered[1].1) && !centered[1].1.is_empty());
        assert_eq!(NAMES_70EC10[6], "ANTARES NIGHT");
        assert_eq!(centered[2], (0x21, ARCADE_TEXT));
        assert_eq!(centered[3], (270, TEXT_ENTERS_NAME));
        assert_eq!(
            crate::pause_menu::language_section(ARCADE_TEXT, 0).replace('#', ""),
            "ARCADE/AMATEUR"
        );
        assert_eq!(
            crate::pause_menu::language_section(TEXT_ENTERS_NAME, 5),
            "INTRODUZIR NOME"
        );
    }

    #[test]
    fn lf07_complete_lap_saves_driver_name_and_not_from_old_rec() {
        use crate::menus::Phase;
        let dir = std::env::temp_dir().join("lm24_lf07_piloto");
        let mut c = race(1);
        let mut r = branches_with_lap(&dir, &mut c);
        let mut b = std::fs::read(&r.reading_rec[0]).unwrap();
        for i in 0..6 {
            b[REC_NAMES + i * 16..REC_NAMES + i * 16 + 6].copy_from_slice(b"OLDONE");
        }
        std::fs::write(&r.reading_rec[0], b).unwrap();
        r.driver_name = name_16("DUKE");
        assert!(!branch_step_with(&mut r, &mut c, false).open_name);
        assert!(r.name.is_none());
        assert!(request_name_in_output(&mut r, c.player.laps.best_and_partial()));
        let n = r.name.as_ref().unwrap();
        assert_eq!(&n.state.input.name[..5], b"DUKE\0");
        assert_eq!(n.state.input.length, 4);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Phase::RecordName)
            .insert_resource(r)
            .add_systems(Update, name_system.run_if(in_name));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert_eq!(*app.world().resource::<Phase>(), Phase::Race);
        let rec = load_rec(&[dir.join("Records").join("gravado.rec")]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rec[0].times[0], 300);
        assert_eq!(&rec[0].names[0][..5], b"DUKE\0");
        assert_eq!(&rec[0].names[1][..7], b"OLDONE\0");
    }

    #[test]
    fn name_int06_keys_only_set_z_0_9_space() {
        assert_eq!(key_to_char(KeyCode::KeyA), Some(b'A'));
        assert_eq!(key_to_char(KeyCode::KeyZ), Some(b'Z'));
        assert_eq!(key_to_char(KeyCode::Digit7), Some(b'7'));
        assert_eq!(key_to_char(KeyCode::Space), Some(b' '));
        assert_eq!(key_to_char(KeyCode::Minus), None);
    }

    #[test]
    fn int06_pit_opens_runs_menu_in_step_and_receives_keys() {
        let mut c = race(1);
        let mut r = BranchesInRace::new();
        r.start(session(), 0);
        r.pit_car.driver = STOPPED_DRIVER;
        r.open_pit();
        assert!(r.pit_open_menu);
        r.pit.sounds.tires = true;
        branch_step_with(&mut r, &mut c, false);
        assert_eq!(r.pit_effects.sounds, vec![0x34], "the menu ran in the step");
        let mut app = App::new();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::ArrowDown);
        app.add_plugins(MinimalPlugins)
            .insert_resource(keys)
            .insert_resource(r)
            .add_systems(Update, pit_system);
        app.update();
        let t = app.world().resource::<BranchesInRace>().pit_keys;
        assert!(t.low && !t.top && !t.enter);
        assert_eq!(app.world_mut().query::<&Text>().iter(app.world()).count(), 0);
    }
}
