//! The start-up introduction, before the first menu screen.
//!
//! The original (`frontend_init`, `0x100196a0`), on its 1st call (`game+0x18 == 0`), shows
//! `int0.f24` («BRUNO BONNELL PRESENTS») for up to 5,000 ms (`timeGetTime`) or until Esc, plays
//! `info.avi` and then `pc_lm_int.avi` (`FUN_10016a60`; Esc skips the current video, it does not
//! close the game) and consumes Esc (`DAT_101eee84 = 0`).

use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use lm24_data::f24::{ChannelOrder, F24Image};

use crate::menus::{in_menus, Phase, AppMenus};
use crate::video_player::VideoInTravel;

/// How long `int0` stays on screen without a key (`timeGetTime() < 5000`).
pub const INITIAL_CANVA_SECONDS: f32 = 5.0;

/// The step of the introduction, in the order of `frontend_init`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntroStep {
    /// `int0.f24` (5 s or Esc).
    InitialCanvas,
    /// `info.avi` (Infogrames).
    Info,
    /// `pc_lm_int.avi` (the main introduction).
    MainText,
    /// Finished: the menus appear.
    End,
}

impl IntroStep {
    fn next(self) -> Self {
        match self {
            Self::InitialCanvas => Self::Info,
            Self::Info => Self::MainText,
            Self::MainText | Self::End => Self::End,
        }
    }
}

/// What the player says about a step in this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepResult {
    /// Still playing (the initial screen is always in this state: its time belongs to
    /// [`IntroState`]).
    Playing,
    /// The video reached its end.
    Finished,
    /// It did not open (no file or no decoder): goes to the next one, without a panic.
    Failed,
}

/// Who shows each step. The real one ([`RealPlayer`]) reads the game files; the tests use a fake.
pub trait Player {
    /// Shows/advances the step by `dt` seconds. The 1st call with a new step opens it.
    fn play(&mut self, this_step: IntroStep, dt: f32) -> StepResult;
    /// The intro ended (or the step was skipped and does not come back): drops whatever is open.
    fn stop(&mut self) {}
}

/// The state of the sequence.
#[derive(Debug, Clone, PartialEq)]
pub struct IntroState {
    pub this_step: IntroStep,
    /// Seconds on the initial screen.
    pub time_in_canvas: f32,
    /// The intro is running (the menus are hidden).
    pub active: bool,
    /// Already played in this process: not repeated.
    pub already_played: bool,
}

impl Default for IntroState {
    fn default() -> Self {
        Self {
            this_step: IntroStep::End,
            time_in_canvas: 0.0,
            active: false,
            already_played: false,
        }
    }
}

impl IntroState {
    /// Starts the intro, only if it has not played yet (once per process).
    pub fn start(&mut self) -> bool {
        if self.already_played || self.active {
            return false;
        }
        *self = Self {
            this_step: IntroStep::InitialCanvas,
            time_in_canvas: 0.0,
            active: true,
            already_played: false,
        };
        true
    }
}

/// What the intro receives in each frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct IntroInput {
    /// Esc was pressed in this frame (`just_pressed`: the original compares with the previous
    /// value).
    pub esc: bool,
    /// The seconds of this frame.
    pub dt: f32,
}

/// Why the step changed (for the log).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Time,
    Esc,
    Finished,
    Failed,
}

/// One frame of the intro. Returns `Some((from, to, reason))` when the step changes.
pub fn run_step(
    state: &mut IntroState,
    input: IntroInput,
    player: &mut dyn Player,
) -> Option<(IntroStep, IntroStep, Reason)> {
    if !state.active {
        return None;
    }
    let from = state.this_step;
    let reason = if input.esc {
        Some(Reason::Esc)
    } else {
        match player.play(from, input.dt) {
            StepResult::Failed => Some(Reason::Failed),
            StepResult::Finished => Some(Reason::Finished),
            StepResult::Playing if from == IntroStep::InitialCanvas => {
                state.time_in_canvas += input.dt;
                (state.time_in_canvas >= INITIAL_CANVA_SECONDS).then_some(Reason::Time)
            }
            StepResult::Playing => None,
        }
    }?;
    let to = from.next();
    state.this_step = to;
    if to == IntroStep::End {
        state.active = false;
        state.already_played = true;
        player.stop();
    }
    Some((from, to, reason))
}


/// The player that reads the game files (read only): `int0.f24` and the two `.avi`.
pub struct RealPlayer {
    /// The `Data` folder of the installation.
    data: PathBuf,
    current: Option<IntroStep>,
    video: Option<VideoInTravel>,
    /// The frame to show: RGBA, width, height.
    board: Option<(Vec<u8>, u32, u32)>,
}

impl RealPlayer {
    pub fn new(root: &Path) -> Self {
        Self {
            data: lm24_core::game_dir::data_dir(root),
            current: None,
            video: None,
            board: None,
        }
    }

    /// The file of each step.
    pub fn file(&self, this_step: IntroStep) -> Option<PathBuf> {
        match this_step {
            IntroStep::InitialCanvas => Some(self.data.join("Frontend").join("int0.f24")),
            IntroStep::Info => Some(self.data.join("avi").join("info.avi")),
            IntroStep::MainText => Some(self.data.join("avi").join("pc_LM_int.AVI")),
            IntroStep::End => None,
        }
    }

    fn open(&mut self, this_step: IntroStep) -> bool {
        self.video = None;
        let Some(path) = self.file(this_step) else {
            return false;
        };
        if this_step == IntroStep::InitialCanvas {
            let read = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| F24Image::parse(&b).map_err(|e| e.to_string()));
            return match read {
                Ok(img) => {
                    println!(
                        "introduction: {} ({}x{})",
                        path.display(),
                        img.width(),
                        img.height()
                    );
                    self.board =
                        Some((img.to_rgba8(ChannelOrder::Rgb), img.width(), img.height()));
                    true
                }
                Err(e) => {
                    println!(
                        "introduction: no initial screen ({}: {e}) — going to the video",
                        path.display()
                    );
                    false
                }
            };
        }
        match VideoInTravel::open(&path) {
            Some((v, first)) => {
                self.board = Some((first, v.width, v.height));
                self.video = Some(v);
                true
            }
            None => {
                println!(
                    "introduction: {} did not play — going to the next one",
                    path.display()
                );
                false
            }
        }
    }
}

impl Player for RealPlayer {
    fn play(&mut self, this_step: IntroStep, dt: f32) -> StepResult {
        if self.current != Some(this_step) {
            self.current = Some(this_step);
            return if self.open(this_step) {
                StepResult::Playing
            } else {
                StepResult::Failed
            };
        }
        let Some(v) = self.video.as_mut() else {
            return StepResult::Playing;
        };
        match v.advance(dt) {
            Ok(Some(q)) => {
                let (l, a) = (v.width, v.height);
                self.board = Some((q, l, a));
                StepResult::Playing
            }
            Ok(None) => StepResult::Playing,
            Err(()) => StepResult::Finished,
        }
    }

    fn stop(&mut self) {
        self.video = None;
    }
}

/// The intro in the `App`. Inserted by `main` only on a normal start with a window.
#[derive(Resource)]
pub struct Intro {
    pub state: IntroState,
    player: RealPlayer,
    /// The node that covers the screen (black background) and the image node.
    root: Option<Entity>,
    image: Option<Entity>,
    /// The current texture and its size.
    texture: Option<(Handle<Image>, u32, u32)>,
}

impl Intro {
    /// An active intro (it will play in the 1st frame).
    pub fn new(root: &Path) -> Self {
        let mut state = IntroState::default();
        state.start();
        Self {
            state,
            player: RealPlayer::new(root),
            root: None,
            image: None,
            texture: None,
        }
    }
}

/// `true` if the intro does not need the `App` (off or finished).
fn without_intro(intro: &Option<Res<Intro>>) -> bool {
    intro.as_ref().is_none_or(|i| !i.state.active)
}

/// The menus are visible and running: the intro is not playing. The `run_if` of `frontend_step`.
pub fn visible_menus(phase: Res<Phase>, intro: Option<Res<Intro>>) -> bool {
    in_menus(phase) && without_intro(&intro)
}

/// One frame of the intro: Esc (consumed), the step, the frame into the texture, and at the end
/// removes the overlay.
pub fn run_intro(
    mut commands: Commands,
    intro: Option<ResMut<Intro>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    mut nodes: Query<&mut Node>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    menus: Option<Res<AppMenus>>,
    mut controller: Option<ResMut<crate::controller::ControllerOn>>,
) {
    let Some(mut intro) = intro else { return };
    if !intro.state.active {
        return;
    }
    let intro = &mut *intro;
    if intro.root.is_none() {
        // The overlay: a black node covering everything (above the menus) with the image in the
        // centre.
        let image = commands
            .spawn((
                Node::default(),
                ImageNode {
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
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
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(Color::BLACK),
                GlobalZIndex(i32::MAX / 2),
            ))
            .add_child(image)
            .id();
        intro.root = Some(root);
        intro.image = Some(image);
        println!("introduction: starts (int0 {INITIAL_CANVA_SECONDS} s or Esc -> info.avi -> pc_LM_int.AVI -> menus)");
    }
    // Pad (improvement over the original): × and ○ skip like `Esc`.
    let by_controller = controller.as_deref().is_some_and(|c| {
        c.played(crate::controller::CROSS_BUTTON) || c.played(crate::controller::CIRCLE_BUTTON)
    });
    let esc = keys.just_pressed(KeyCode::Escape) || by_controller;
    if by_controller {
        // Consumed, like `Esc`: the press does not reach the menus.
        if let Some(c) = controller.as_deref_mut() {
            c.consume_touches();
        }
    }
    if esc {
        // Consumed (the original's `DAT_101eee84 = 0`): does not reach the menus.
        keys.clear_just_pressed(KeyCode::Escape);
    }
    // The 1st frame brings the start-up time (the `.pck`, the fonts); it does not count for the 5
    // s.
    let input = IntroInput {
        esc,
        dt: time.delta_secs().min(0.1),
    };
    let Intro {
        state, player, ..
    } = intro;
    if let Some((from, to, reason)) = run_step(state, input, player) {
        println!("introduction: {from:?} -> {to:?} ({reason:?})");
    }
    // The new frame into the texture (a new one if the size changed: 640×480 → 320×240).
    if let Some((rgba, l, a)) = intro.player.board.take() {
        let same = intro
            .texture
            .as_ref()
            .is_some_and(|(_, tl, ta)| *tl == l && *ta == a);
        if same {
            if let Some(mut img) = intro
                .texture
                .as_ref()
                .and_then(|(h, ..)| images.get_mut(h))
            {
                if let Some(data) = img.data.as_mut() {
                    if data.len() == rgba.len() {
                        data.copy_from_slice(&rgba);
                    }
                }
            }
        } else {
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
            // Through `commands`, not a query: in the 1st frame the node was only just created.
            if let Some(e) = intro.image {
                commands.entity(e).insert(ImageNode {
                    image: h.clone(),
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                });
            }
            intro.texture = Some((h, l, a));
        }
    }
    // The 4:3 rectangle for the window size of this frame.
    if let (Some(e), Some(j)) = (intro.image, window.iter().next()) {
        let [l, a] = area_4_per_3(j.width(), j.height());
        if let Ok(mut node) = nodes.get_mut(e) {
            if node.width != Val::Px(l) || node.height != Val::Px(a) {
                node.width = Val::Px(l);
                node.height = Val::Px(a);
                println!(
                    "introduction: window {}x{} -> 4:3 image {l}x{a} in the centre",
                    j.width(),
                    j.height()
                );
            }
        }
    }
    if !intro.state.active {
        if let Some(r) = intro.root.take() {
            commands.entity(r).despawn();
        }
        intro.image = None;
        if let Some((h, ..)) = intro.texture.take() {
            images.remove(&h);
        }
        println!(
            "introduction: end — the menus appear (screen {})",
            menus
                .map(|m| m.0.menus.screen.to_string())
                .unwrap_or_else(|| "?".into())
        );
    }
}

/// The largest 4:3 rectangle that fits in the window (`width × height`): the intro is always 4:3,
/// with black bars.
pub fn area_4_per_3(width: f32, height: f32) -> [f32; 2] {
    let l = width.min(height * 4.0 / 3.0).max(1.0);
    [l, l * 3.0 / 4.0]
}

/// `true` if the normal start should play the intro: not with `LM24_NO_INTRO=1` nor in the
/// diagnostic modes.
pub fn requested(without_intro: Option<&str>, shortcut: bool) -> bool {
    !shortcut && without_intro.map(str::trim) != Some("1")
}

#[cfg(test)]
mod tests {
    use super::*;
    use IntroStep::*;

    #[derive(Default)]
    struct False {
        open: Vec<IntroStep>,
        last: Vec<(IntroStep, Option<u32>)>,
        gap: Vec<IntroStep>,
        calls: u32,
        stopped: bool,
    }

    impl Player for False {
        fn play(&mut self, this_step: IntroStep, _dt: f32) -> StepResult {
            if self.open.last() != Some(&this_step) {
                self.open.push(this_step);
                self.calls = 0;
                if self.gap.contains(&this_step) {
                    return StepResult::Failed;
                }
            }
            self.calls += 1;
            match self
                .last
                .iter()
                .find(|(p, _)| *p == this_step)
                .and_then(|(_, n)| *n)
            {
                Some(n) if self.calls >= n => StepResult::Finished,
                _ => StepResult::Playing,
            }
        }
        fn stop(&mut self) {
            self.stopped = true;
        }
    }

    fn board(e: &mut IntroState, r: &mut False, esc: bool, dt: f32) {
        run_step(e, IntroInput { esc, dt }, r);
    }

    #[test]
    fn order_is_int0_main_info_and_after_menus() {
        let mut e = IntroState::default();
        assert!(e.start());
        let mut r = False {
            last: vec![(Info, Some(3)), (MainText, Some(2))],
            ..Default::default()
        };
        let mut steps = 0;
        while e.active && steps < 1000 {
            board(&mut e, &mut r, false, 0.1);
            steps += 1;
        }
        assert_eq!(r.open, vec![InitialCanvas, Info, MainText]);
        assert_eq!(e.this_step, End);
        assert!(!e.active && e.already_played && r.stopped);
    }

    #[test]
    fn initial_canvas_lasts_5_s_or_until_to_esc() {
        let mut e = IntroState::default();
        e.start();
        let mut r = False::default();
        board(&mut e, &mut r, false, 4.999);
        assert_eq!(e.this_step, InitialCanvas, "at 4.999 s it is still the initial screen");
        board(&mut e, &mut r, false, 0.001);
        assert_eq!(e.this_step, Info, "at 5.000 s it goes to info");

        let mut e = IntroState::default();
        e.start();
        board(&mut e, &mut r, false, 1.0);
        let changed = run_step(&mut e, IntroInput { esc: true, dt: 0.0 }, &mut r);
        assert_eq!(
            changed,
            Some((InitialCanvas, Info, Reason::Esc)),
            "an Esc at 1 s goes straight to info"
        );
    }

    #[test]
    fn esc_skips_one_video_of_each_time_and_does_not_close() {
        let mut e = IntroState::default();
        e.start();
        let mut r = False::default();
        board(&mut e, &mut r, true, 0.0);
        board(&mut e, &mut r, false, 0.1);
        assert_eq!(e.this_step, Info);
        board(&mut e, &mut r, true, 0.0);
        assert_eq!(e.this_step, MainText, "Esc in info -> the main one starts");
        assert!(e.active);
        board(&mut e, &mut r, true, 0.0);
        assert_eq!(e.this_step, End, "Esc in the main one -> the menus");
        assert!(!e.active && e.already_played);
    }

    #[test]
    fn without_files_passes_ahead_without_panic() {
        let mut e = IntroState::default();
        e.start();
        let mut r = False {
            gap: vec![InitialCanvas, Info, MainText],
            ..Default::default()
        };
        for _ in 0..3 {
            board(&mut e, &mut r, false, 0.1);
        }
        assert_eq!(r.open, vec![InitialCanvas, Info, MainText]);
        assert!(!e.active, "all three failed -> menus");
        let mut e = IntroState::default();
        e.start();
        let mut r = False {
            gap: vec![Info],
            ..Default::default()
        };
        board(&mut e, &mut r, true, 0.0);
        board(&mut e, &mut r, false, 0.1);
        assert_eq!(e.this_step, MainText);
    }

    #[test]
    fn only_plays_one_time_per_process() {
        let mut e = IntroState::default();
        e.start();
        let mut r = False::default();
        for _ in 0..3 {
            board(&mut e, &mut r, true, 0.0);
        }
        assert!(e.already_played);
        assert!(!e.start(), "the 2nd time it does not start again");
        assert!(!e.active);
        assert_eq!(
            run_step(&mut e, IntroInput { esc: true, dt: 1.0 }, &mut r),
            None
        );
    }

    #[test]
    fn intro_is_always_4_per_3() {
        assert_eq!(area_4_per_3(640.0, 480.0), [640.0, 480.0]);
        assert_eq!(
            area_4_per_3(2560.0, 1009.0),
            [1009.0 * 4.0 / 3.0, 1009.0],
            "wide window: side bars"
        );
        assert_eq!(
            area_4_per_3(800.0, 900.0),
            [800.0, 600.0],
            "tall window: bars at the top and bottom"
        );
    }

    #[test]
    fn only_start_normal_requests_intro() {
        assert!(requested(None, false));
        assert!(!requested(Some("1"), false), "LM24_NO_INTRO=1");
        assert!(!requested(None, true), "LM24_NO_MENUS=1");
        assert!(requested(Some("0"), false));
    }

    #[test]
    fn intro_files_are_in_install() {
        let root = Path::new(r"C:\Infogrames Games\Le Mans 24 Hours");
        if !root.is_dir() {
            return;
        }
        let r = RealPlayer::new(root);
        for p in [InitialCanvas, Info, MainText] {
            let f = r.file(p).unwrap();
            assert!(f.is_file(), "{p:?}: {}", f.display());
        }
        let b = std::fs::read(r.file(InitialCanvas).unwrap()).unwrap();
        let img = F24Image::parse(&b).unwrap();
        assert_eq!((img.width(), img.height()), (640, 480));
    }
}
