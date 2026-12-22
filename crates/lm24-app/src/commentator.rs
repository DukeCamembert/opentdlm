//! The commentator: `com_Play(id)` of `sound.dll` (`0x10001a20`) and the places that call it.
//!
//! The index (`FUN_10001f90`) is `Comment.dat`, in blocks; the `id` of `com_Play` is the block
//! index. Each block has `+0x00` = the last line played (0 on loading), `+0x04` = the priority
//! (96..100) and, per language, `n` lines (`.cav` files). A new request only interrupts the current
//! line if its priority is higher.

use std::path::{Path, PathBuf};

/// The key of the commentary voice in the `Scene` (to know whether it still speaks and to stop it).
pub const VOICE_KEY: (usize, u32) = (usize::MAX, 0xC0);

/// A block of the index, already in the chosen language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentaryBlock {
    /// `+0x04`: the priority (the block's `u32`).
    pub priority: u32,
    /// The lines (`.cav`) of the language.
    pub lines: Vec<String>,
}

/// What `com_Play` decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Nothing to play (no lines, or the current one has priority).
    Nothing,
    /// Play the line `name` of the block; `interrupt` = stop the current one first.
    Play { block: usize, name: String, interrupt: bool },
}

/// The state of the commentator (`DAT_1000f1f0` and `DAT_1001f054`).
#[derive(Debug, Clone)]
pub struct Commentator {
    pub blocks: Vec<CommentaryBlock>,
    /// `+0x00` of each block: the last line played (0 on loading).
    last: Vec<usize>,
    /// `DAT_1001f054`: the block that is (or was) playing.
    current: Option<usize>,
    folder: PathBuf,
    rng: u32,
}

impl Commentator {
    pub fn new(blocks: Vec<CommentaryBlock>, folder: PathBuf) -> Self {
        let n = blocks.len();
        Commentator {
            blocks,
            last: vec![0; n],
            current: None,
            folder,
            rng: 0x1234_5678,
        }
    }

    /// Opens the index of the installation in the `language` of the texts (`+0x14`).
    pub fn open(root: &Path, language: usize) -> Option<Self> {
        let l = lm24_engine::audio::Commentary::open_in_language(root, language)?;
        let blocks = l
            .index()
            .blocks()
            .iter()
            .map(|b| CommentaryBlock {
                priority: b.id,
                lines: b.by_language[language].iter().map(|f| f.name.clone()).collect(),
            })
            .collect();
        Some(Self::new(blocks, l.folder().to_path_buf()))
    }

    /// The `rand()` of `sound.dll` (the CRT; its seed is the time, so there is no sequence to
    /// copy): a simple LCG.
    fn rand(&mut self) -> u32 {
        self.rng = self.rng.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.rng >> 16) & 0x7fff
    }

    /// `com_Play(id)`; `speaking` = the commentary voice is still playing.
    pub fn with_play(&mut self, id: u32, speaking: bool) -> Decision {
        let i = id as usize;
        let Some(b) = self.blocks.get(i) else {
            return Decision::Nothing;
        };
        let n = b.lines.len();
        if n == 0 {
            return Decision::Nothing;
        }
        let mut interrupt = false;
        if speaking {
            if let Some(cur) = self.current {
                if self.blocks[cur].priority <= b.priority {
                    return Decision::Nothing;
                }
                interrupt = true;
            }
        }
        let take = if n < 2 {
            0
        } else {
            let mut t = self.rand() as usize % n;
            while t == self.last[i] {
                t = self.rand() as usize % n;
            }
            self.last[i] = t;
            t
        };
        self.current = Some(i);
        Decision::Play {
            block: i,
            name: self.blocks[i].lines[take].clone(),
            interrupt,
        }
    }

    /// The path of the `.cav`.
    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }
}

/// `FUN_00419ef0`: the comment for the countdown `c` (`0x6c1a74`), or `None`.
pub fn count_commentary(c: i32) -> Option<u32> {
    if c <= -0x1f {
        return None;
    }
    // `n = c/30 + 1` with the original's division (rounds down for negatives).
    let q = (c.unsigned_abs() / 30) as i32;
    let q = if c < 0 { !q } else { q };
    let n = q + 1;
    if !(0..4).contains(&n) {
        return None;
    }
    if (c + 1).rem_euclid(30) != 0 {
        return None;
    }
    Some(if n < 1 { 0x65 } else { (100 - n) as u32 })
}

/// `CarGateHit`, the player's new lap `v` (`+0x253c`), with `race_laps` = `0x4bd96c` (modes ≠ 1 and
/// ≠ 5).
pub fn lap_commentary(v: i32, race_laps: i32) -> Option<u32> {
    if race_laps == v && race_laps > 1 {
        return Some(0x85);
    }
    if v < race_laps || (race_laps == 1 && v == 1) {
        return match v {
            v if v < 0x10 => Some((v + 0x74) as u32),
            0x11 => Some(0x86),
            0x12 => Some(0x87),
            0x13 => Some(0x88),
            _ => None,
        };
    }
    None
}

/// The `SHORTINTRO`/`LONGINTRO`/`LEMANSINTRO` of each `CAR` block of `lmcars.ls` (`car+0x265c`,
/// `+0x2660`, …).
pub fn opening_lines_per_model(
    ls: &lm24_data::ls::LevelScript,
) -> std::collections::BTreeMap<String, [u32; 3]> {
    let mut map = std::collections::BTreeMap::<String, [u32; 3]>::new();
    let mut current: Option<String> = None;
    for c in &ls.commands {
        let k = match c.keyword.as_str() {
            "CAR" => {
                current = c.arg(0).map(|m| m.to_ascii_uppercase());
                continue;
            }
            "SHORTINTRO" => 0,
            "LONGINTRO" => 1,
            "LEMANSINTRO" => 2,
            _ => continue,
        };
        if let (Some(m), Some(n)) = (current.as_ref(), c.arg_i64(0)) {
            map.entry(m.clone()).or_default()[k] = n as u32;
        }
    }
    map
}

/// `0x4bd96c` do Practice (`FUN_00425b50`).
pub const PRACTICE_LAPS: i32 = 999;

#[cfg(test)]
mod tests {
    use super::*;

    fn with(blocks: &[(u32, usize)]) -> Commentator {
        Commentator::new(
            blocks
                .iter()
                .map(|&(p, n)| CommentaryBlock {
                    priority: p,
                    lines: (0..n).map(|k| format!("f{k}.cav")).collect(),
                })
                .collect(),
            PathBuf::new(),
        )
    }

    #[test]
    fn count_says_3_2_1_and_go() {
        let said: Vec<(i32, u32)> = (-40..=95)
            .rev()
            .filter_map(|c| count_commentary(c).map(|id| (c, id)))
            .collect();
        assert_eq!(said, vec![(89, 97), (59, 98), (29, 99), (-1, 0x65)]);
    }

    #[test]
    fn opening_lines_comes_from_block_car() {
        let root = lm24_core::game_dir::root();
        let Ok(ls) = lm24_data::ls::LevelScript::open(
            lm24_core::game_dir::data_dir(&root).join("lmcars").join("lmcars.ls"),
        ) else {
            return;
        };
        let m = opening_lines_per_model(&ls);
        assert_eq!(m.get("LMCAR02"), Some(&[15, 46, 78]));
        assert_eq!(m.get("LMCAR20"), Some(&[17, 62, 62]));
    }

    #[test]
    fn practice_laps() {
        assert_eq!(lap_commentary(1, PRACTICE_LAPS), Some(0x75));
        assert_eq!(lap_commentary(15, PRACTICE_LAPS), Some(0x83));
        assert_eq!(lap_commentary(16, PRACTICE_LAPS), None);
        assert_eq!(lap_commentary(17, PRACTICE_LAPS), Some(0x86));
        assert_eq!(lap_commentary(20, PRACTICE_LAPS), None);
        assert_eq!(lap_commentary(5, 5), Some(0x85));
    }

    #[test]
    fn without_lines_does_not_play() {
        let mut c = with(&[(100, 0)]);
        assert_eq!(c.with_play(0, false), Decision::Nothing);
        assert_eq!(c.with_play(9, false), Decision::Nothing);
    }

    #[test]
    fn one_only_line_and_always_0_and_several_never_repeat() {
        let mut c = with(&[(100, 1), (100, 3)]);
        for _ in 0..5 {
            assert!(matches!(c.with_play(0, false), Decision::Play { ref name, .. } if name == "f0.cav"));
        }
        let mut last = "f0.cav".to_string();
        for _ in 0..50 {
            let Decision::Play { name, .. } = c.with_play(1, false) else { panic!() };
            assert_ne!(name, last);
            last = name;
        }
    }

    #[test]
    fn only_interrupts_who_has_priority_less() {
        let mut c = with(&[(100, 1), (96, 1), (100, 1)]);
        assert!(matches!(c.with_play(0, false), Decision::Play { interrupt: false, .. }));
        assert_eq!(c.with_play(2, true), Decision::Nothing);
        assert!(matches!(c.with_play(1, true), Decision::Play { interrupt: true, .. }));
        assert_eq!(c.with_play(0, true), Decision::Nothing);
    }
}

/// The state of the system.
#[derive(Default)]
pub struct SystemState {
    commentator: Option<Option<Commentator>>,
    last_count: Option<i32>,
    /// The `+0x253c` already seen (it only goes up).
    last_lap: i32,
    last_step: u64,
    /// The language with which the [`Commentator`] was opened.
    language: usize,
    heard: HeardEnd,
}

/// A line ends when it has been heard completely, not when its last sample is mixed.
#[derive(Default)]
struct HeardEnd {
    mixed: bool,
    /// When the last sample already mixed is heard (seconds of the system clock).
    until: f64,
}

impl HeardEnd {
    /// `true` while the last line is still in the card's queue. `row` = the seconds still to be
    /// heard.
    fn by_hear(&mut self, mixing: bool, now: f64, row: f64) -> bool {
        if self.mixed && !mixing {
            self.until = now + row;
        }
        self.mixed = mixing;
        !mixing && now < self.until
    }
}

/// The commentary voice is still being mixed.
fn speaking(scene: &lm24_engine::audio::Scene) -> bool {
    scene.voices
        .iter()
        .any(|v| v.key == Some(VOICE_KEY) && !v.finished)
}

/// One call of `com_Play(id)` on the voice of the sound `Scene`; `in_row` = the previous one is
/// still heard.
fn play(
    c: &mut Commentator,
    scene: &mut lm24_engine::audio::Scene,
    in_row: bool,
    id: u32,
    origin: &str,
) {
    match c.with_play(id, in_row || speaking(scene)) {
        // The Time Attack clock asks in every frame: its refusals are not logged.
        Decision::Nothing if origin == "clock" => {}
        Decision::Nothing => println!("commentator: ComPlay(0x{id:x}) [{origin}] — nothing (no lines or priority)"),
        Decision::Play { name, interrupt, .. } => {
            let Ok(bytes) = std::fs::read(c.path(&name)) else {
                println!("commentator: ComPlay(0x{id:x}) [{origin}] — {name} cannot be read");
                return;
            };
            if interrupt {
                scene.voices.retain(|v| v.key != Some(VOICE_KEY));
            }
            let mut v = lm24_engine::audio::PlayingVoice::from_cav(&bytes);
            v.key = Some(VOICE_KEY);
            scene.join(v);
            println!(
                "commentator: ComPlay(0x{id:x}) [{origin}] — {name}{}",
                if interrupt { " (interrupts)" } else { "" }
            );
        }
    }
}

/// The comments of the race: the countdown, the laps and the radio of the player's body.
pub fn race_commentary(
    race: Option<ResMut<crate::Race>>,
    sound: Option<ResMut<crate::AppSound>>,
    game: Option<Res<crate::Game>>,
    session: Option<Res<crate::branch_binding::RaceSession>>,
    menus: Option<Res<crate::menus::AppMenus>>,
    hud_lines: Option<ResMut<crate::race_hud_bevy::HudLines>>,
    time: Option<Res<Time<Real>>>,
    mut state: Local<SystemState>,
) {
    // Always emptied (also when muted), so that requests from old frames do not pile up.
    let hud_requests = hud_lines.map_or_else(Vec::new, |mut f| std::mem::take(&mut f.0));
    let (Some(mut race), Some(mut sound)) = (race, sound) else {
        return;
    };
    // The language of the texts (`+0x14`): `sound.dll` reads it for each line, so the folder
    // changes with it.
    let language = usize::from(menus.as_deref().map_or(0, |m| m.0.menus.options.language));
    if state.commentator.is_none() || state.language != language {
        let c = game.as_deref().and_then(|j| Commentator::open(&j.runtime.root, language));
        println!(
            "commentator: {}",
            match &c {
                Some(c) => format!(
                    "{} blocks of Comment.dat (language {language}, lines from {})",
                    c.blocks.len(),
                    c.folder.display()
                ),
                None => "no Comment.dat — muted".to_string(),
            }
        );
        state.commentator = Some(c);
        state.language = language;
    }
    let mode = session.as_deref().map_or(0, |s| s.session_kind);
    let c = &mut race.0;
    let kind = c.kind_raw_session;
    // Restart: the counters start again.
    if c.steps < state.last_step {
        state.last_count = None;
        state.last_lap = 0;
    }
    state.last_step = c.steps;
    let requests = std::mem::take(&mut c.smoke.with_play_requests);
    let mut from_opening = std::mem::take(&mut c.requested_opening_lines);
    let count = c.player.effective_count();
    let lap = c.player.laps.progress.sim.lap;
    let SystemState {
        commentator,
        last_count,
        last_lap,
        heard,
        ..
    } = &mut *state;
    let Some(Some(with)) = commentator.as_mut() else {
        return;
    };
    // The 1st time (and after a restart): the initial `+0x253c` is not announced.
    if last_count.is_none() {
        *last_lap = lap;
    }
    // Without a sound card the voice does not advance and would never end: `4b20ac` stays 0.
    let with_sign = sound.0.output.is_some();
    let row = sound.0.output.as_ref().map_or(0.0, |s| s.latency_in_seconds());
    let now = time.map_or(0.0, |t| t.elapsed_secs_f64());
    let scene = &mut sound.0.scene;
    let mut in_row = heard.by_hear(speaking(scene), now, row);
    // The opening was skipped: `com_Stop` (`0x45130f`) comes before everything else.
    if std::mem::take(&mut c.stop_commentary) {
        scene.voices.retain(|v| v.key != Some(VOICE_KEY));
        *heard = HeardEnd::default();
        in_row = false;
        // The opening lines still waiting their turn were requested before the skip: in the
        // original their `ComPlay` (`0x40ddc0`) had already run, and `com_Stop` (`0x45130f`)
        // silences them. Here they never get to play.
        from_opening.clear();
    }
    // `FUN_00419ef0` (not in mode 8; in 5 `RaceRender` `0x45945e` calls `FUN_00406d20` instead).
    if mode != 8 && kind != 5 {
        let before = last_count.unwrap_or(count);
        if count < before {
            for v in (count..before).rev() {
                if let Some(id) = count_commentary(v) {
                    play(with, scene, in_row, id, "countdown");
                }
            }
        }
    }
    *last_count = Some(count);
    // `CarGateHit`, new lap (modes ≠ 1, ≠ 5).
    if lap > *last_lap {
        for v in *last_lap + 1..=lap {
            if mode == 0 {
                if let Some(id) = lap_commentary(v, PRACTICE_LAPS) {
                    play(with, scene, in_row, id, "lap");
                }
            }
        }
        *last_lap = lap;
    }
    // The radio of the player's body (`0x90..0x92`).
    for id in requests {
        play(with, scene, in_row, id, "radio");
    }
    // `PlayerDrive` (Pits On): `0xc1` (low fuel, `0x43a3f0`) and out of fuel (`0x43a3a9`).
    for id in std::mem::take(&mut c.player.player_drive_lines) {
        let id = if id == crate::simulation::LINE_WITHOUT_FUEL {
            match mode {
                5 => 0x96,
                4 => 0x97,
                _ => continue,
            }
        } else {
            id
        };
        play(with, scene, in_row, id, "fuel");
    }
    // The `CarDynamics` warnings (`0x9c` worn tyres or hot engine, `0x9b` blown engine).
    for id in std::mem::take(&mut c.player.car_dynamics_lines) {
        play(with, scene, in_row, id, "dynamics");
    }
    // `CarGateHit` when opening the pit menu (`0x9d`/`0x9f`, not in Practice).
    for id in std::mem::take(&mut c.player.car_gate_hit_lines) {
        play(with, scene, in_row, id, "pit");
    }
    // Opening 1 (`0x40ddc0`): the name and class of each car on the grid, also in mode 8.
    for id in from_opening {
        play(with, scene, in_row, id, "opening");
    }
    // The Time Attack HUD (`0x407e66`: the line `0x5e` of the clock at 5.00 s, in every frame).
    for id in hud_requests {
        play(with, scene, in_row, id, "clock");
    }
    c.speaking_commentary_4b20ac = with_sign && (in_row || speaking(scene));
}

use bevy::prelude::{Local, Real, Res, ResMut, Time};

#[cfg(test)]
mod end_tests {
    use super::HeardEnd;

    #[test]
    fn line_finishes_when_if_finishes_of_hear() {
        let mut f = HeardEnd::default();
        assert!(!f.by_hear(false, 0.0, 0.2), "without a line there is nothing to hear");
        assert!(!f.by_hear(true, 9.9, 0.25), "while mixing, the voice decides");
        assert!(f.by_hear(false, 10.0, 0.25));
        assert!(f.by_hear(false, 10.2, 0.9));
        assert!(!f.by_hear(false, 10.25, 0.9));
    }
}
