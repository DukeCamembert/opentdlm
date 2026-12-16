//! The start, the teardown and the frame of the race.
//!
//! The original calls `0x4471c0` (`FrontDLL.SetFrontEndData`) before loading the race data; the
//! first thing it does is `FUN_00452cd0` (`0x452cd0`), which seeds the two Park-Miller generators
//! ([`seed`]).

use lm24_engine::particles::Generator;

/// The initial seed of the two generators (`0x4cb2f` = 314159, truncated pi), read in
/// `FUN_00452cd0`.
pub const SEED: i32 = 0x4c_b2f;

/// The default value of `DAT_006c9fc4`: how many extra steps the first seed takes.
pub const DEFAULT_STEPS: i32 = 400;

/// The two Park-Miller states, in the order of the original (`0x6f23a0`, `0x6f239c`), as
/// `FUN_00452cd0` leaves them.
pub fn seed(dat_006c9fc4: i32) -> (i32, i32) {
    let mut first = Generator::with_state(SEED);
    let mut second = Generator::with_state(SEED);

    if dat_006c9fc4 >= 0 {
        // In `i64` so that the `+ 1` does not overflow at the top of `i32` (the original C wraps).
        for _ in 0..(dat_006c9fc4 as i64 + 1) {
            first.next();
        }
    }
    if dat_006c9fc4 < 1001 {
        for _ in 0..(1001_i64 - dat_006c9fc4 as i64) {
            second.next();
        }
    }

    (first.state, second.state)
}

// ---- Taking the race down (`RaceTeardown`) ----

/// What the teardown releases (the two conditional `free` of `0xA281B8` and `0xA281B4` included).
pub trait Resources {
    fn destroy_polygons(&mut self);
    fn destroy_fisica(&mut self);
    fn close_renderer(&mut self);
    fn close_input(&mut self);
    fn unload_sound(&mut self);
    fn close_capture_avi(&mut self);
    fn has_weather(&self, which: u8) -> bool;
    fn free_weather(&mut self, which: u8);
    fn write_memory(&mut self);
    fn sound_pause(&mut self, pause: bool);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MountedState {
    /// `DAT_006ee0d1 != 0`.
    pub loaded: bool,
    /// `DAT_006eac30`.
    pub track_number: i32,
    /// `DAT_006eaddc`.
    pub dirty_sky: bool,
}

/// `RaceTeardown`. Idempotent: without `loaded` it touches nothing, not even the track number.
pub fn unmount(e: &mut MountedState, r: &mut dyn Resources) -> Result<(), String> {
    if !e.loaded {
        return Ok(());
    }
    if e.track_number > 0x14 {
        e.track_number -= 0x14;
    }
    e.dirty_sky = true;
    r.sound_pause(true);
    r.destroy_polygons();
    r.destroy_fisica();
    r.close_renderer();
    e.loaded = false;
    // (step 8 does nothing in the original: `0x450a90` = `C2 08 00`)
    r.close_input();
    r.unload_sound();
    r.close_capture_avi();
    for which in 0..2u8 {
        if r.has_weather(which) {
            r.free_weather(which);
        }
    }
    r.write_memory();
    Ok(())
}

#[cfg(test)]
mod tests_row_s {
    use super::*;

    // ---- S4 ----
    #[derive(Default)]
    struct RReg {
        log: Vec<&'static str>,
        met: [bool; 2],
    }
    impl Resources for RReg {
        fn destroy_polygons(&mut self) {
            self.log.push("polygons");
        }
        fn destroy_fisica(&mut self) {
            self.log.push("physics");
        }
        fn close_renderer(&mut self) {
            self.log.push("render");
        }
        fn close_input(&mut self) {
            self.log.push("input");
        }
        fn unload_sound(&mut self) {
            self.log.push("sound");
        }
        fn close_capture_avi(&mut self) {
            self.log.push("avi");
        }
        fn has_weather(&self, q: u8) -> bool {
            self.met[q as usize]
        }
        fn free_weather(&mut self, q: u8) {
            self.log.push(if q == 0 { "met0" } else { "met1" });
        }
        fn write_memory(&mut self) {
            self.log.push("memory");
        }
        fn sound_pause(&mut self, p: bool) {
            self.log.push(if p { "pause" } else { "resume" });
        }
    }
    fn at(track: i32) -> MountedState {
        MountedState {
            loaded: true,
            track_number: track,
            dirty_sky: false,
        }
    }

    #[test]
    fn s4_without_loaded_does_not_play_in_nothing() {
        let mut e = MountedState {
            loaded: false,
            track_number: 30,
            dirty_sky: false,
        };
        let mut r = RReg::default();
        unmount(&mut e, &mut r).unwrap();
        assert!(r.log.is_empty());
        assert_eq!(e.track_number, 30);
        assert!(!e.dirty_sky);
    }

    #[test]
    fn step_s4_order() {
        let mut e = at(3);
        let mut r = RReg {
            met: [true, true],
            ..Default::default()
        };
        unmount(&mut e, &mut r).unwrap();
        assert_eq!(
            r.log,
            [
                "pause",
                "polygons",
                "physics",
                "render",
                "input",
                "sound",
                "avi",
                "met0",
                "met1",
                "memory"
            ]
        );
        assert!(!e.loaded && e.dirty_sky);
    }

    #[test]
    fn s4_normalizes_21_40_and_only_inside_guard() {
        for (i, o) in [(21, 1), (40, 20), (20, 20), (0, 0), (1, 1)] {
            let mut e = at(i);
            unmount(&mut e, &mut RReg::default()).unwrap();
            assert_eq!(e.track_number, o);
        }
    }

    #[test]
    fn s4_idempotent() {
        let mut e = at(25);
        let mut r = RReg::default();
        unmount(&mut e, &mut r).unwrap();
        let (n, after) = (r.log.len(), e);
        unmount(&mut e, &mut r).unwrap();
        assert_eq!(r.log.len(), n);
        assert_eq!(e, after);
    }

    #[test]
    fn s4_two_free_only_if_exist() {
        let mut r = RReg {
            met: [false, true],
            ..Default::default()
        };
        unmount(&mut at(1), &mut r).unwrap();
        assert!(!r.log.contains(&"met0"));
        assert_eq!(r.log.iter().filter(|x| **x == "met1").count(), 1);
    }
}

//
// The race frame (`RaceFrame`, `0x450aa0`, original name `Graph.Loop`).
//
// Pure logic: it changes the frame state and returns, in order, the list of requests that the host
// executes.

/// How many times `RaceSimulateCars` runs when resuming (`0xa1` = 161).
pub const STEPS_OF_RESUMES: u32 = 0xa1;
/// `0x15180`: seconds in a day.
pub const DAY_SECONDS: i32 = 0x15180;
/// The 13 commentary marks of type 5, in the order of the original.
pub const COMMENTARY_MILESTONES: [i32; 13] = [
    0x15144, 0x150cc, 0x15054, 0x14f28, 0x14dfc, 0x14a78, 0x146f4, 0x14370, 0x13560, 0x12750,
    0xfd20, 0xa8c0, 0x5460,
];
/// The threshold of the axes (`±0x800`).
pub const AXIS_THRESHOLD: i32 = 0x800;

/// Indices into `keys` (`(addr - 0x708464) / 4`).
pub mod key {
    pub const ESC: usize = 1; // 0x708468
    pub const CONFIRM: usize = 28; // 0x7084d4
    pub const TURBO_CAMERA: usize = 42; // 0x70850c
    /// Scancodes of the arrows (`0xc8`/`0xd0`): index `(addr - 0x708464) / 4`.
    pub const TOP_ARROW: usize = 200; // 0xc8
    pub const LOW_ARROW: usize = 208; // 0xd0
    /// Left/right arrows (`0xcb`/`0xcd` = `0x708790`/`0x708798`), the keys of the pause menu.
    pub const ESQ_ARROW: usize = 203; // 0xcb
    pub const DIR_ARROW: usize = 205; // 0xcd
    pub const MENU_ESQ: usize = 200; // 0x708784
    pub const MENU_TOP: usize = 203; // 0x708790
    pub const LOW_MENU: usize = 205; // 0x708798
    pub const MENU_DIR: usize = 208; // 0x7087a4
    pub const CAM_ROT_MINUS: usize = 75; // 0x708590
    pub const CAM_ROT_MORE: usize = 77; // 0x708598
    pub const CAM_B_MINUS: usize = 71; // 0x708580
    pub const CAM_B_MORE: usize = 79; // 0x7085a0
    pub const CAM_TO_MORE: usize = 72; // 0x708584
    pub const CAM_TO_MINUS: usize = 80; // 0x7085a4
    pub const CAM_RESTORE: usize = 76; // 0x708594
    pub const CAM_SEG_CAR: usize = 78; // 0x70859c
    pub const CAM_ANT_CAR: usize = 74; // 0x70858c
}

/// What `g_dwKeyCheckAll` leaves (`0x708464`, `0x7088b4`, `0x708884/88`, `0x7088d4/d8`).
#[derive(Debug, Clone, PartialEq, Eq, bevy::prelude::Resource)]
pub struct FrameInput {
    pub keys: [bool; 256],
    pub buttons: [bool; 32],
    /// `0x708888`.
    pub axis_x: i32,
    /// `0x708884`.
    pub axis_y: i32,
    /// `0x7088d4` / `0x7088d8`: the mouse (accumulated at the end of the frame).
    pub delta_x: i32,
    pub delta_y: i32,
}

impl Default for FrameInput {
    fn default() -> Self {
        FrameInput {
            keys: [false; 256],
            buttons: [false; 32],
            axis_x: 0,
            axis_y: 0,
            delta_x: 0,
            delta_y: 0,
        }
    }
}

impl FrameInput {
    fn t(&self, i: usize) -> bool {
        self.keys[i]
    }

    /// Converts the `Device` of the engine (256 keys by scancode, 32 buttons, X/Y axes) to the
    /// blocks of `g_dwKeyCheckAll`.
    pub fn from_device(d: &lm24_engine::input::Device) -> Self {
        use lm24_engine::input::{AXIS_X, AXIS_Y};
        let mut e = FrameInput::default();
        for (dst, src) in e.keys.iter_mut().zip(d.keyboard.iter()) {
            *dst = *src;
        }
        for (dst, src) in e.buttons.iter_mut().zip(d.buttons.iter()) {
            *dst = *src;
        }
        e.axis_x = d.axes[AXIS_X];
        e.axis_y = d.axes[AXIS_Y];
        e
    }
}

/// The four signals of the axes (`6ee0c4`, `6ee0c0`, `6ee0c2`, `6ee0c3`) = `(left, right, top,
/// low)`.
pub fn axis_signs(axis_x: i32, axis_y: i32) -> (bool, bool, bool, bool) {
    (
        axis_x < -AXIS_THRESHOLD,
        axis_x > AXIS_THRESHOLD,
        axis_y < -AXIS_THRESHOLD,
        axis_y > AXIS_THRESHOLD,
    )
}

/// Where the position of the sound listener comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listener {
    /// `6fd418` (the camera).
    Camera,
    /// The car of the camera, `(+0x18/1c/20) >> 6`.
    Car,
}

/// What a frame asks of the host (the `App` executes it; the test records it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameRequest {
    /// `(*g_dwKeyCheckAll)()`.
    Input,
    /// `(*g_dwGameNetLoop)(0,0)`: out of scope (network play); only recorded.
    Net,
    /// `4bcf64 += 1` (count of type 5).
    FrameCount,
    /// A function of the executable outside this module: its address.
    Function(u32),
    /// `FUN_0042baa0` + the three roundings (`706290`, `6fd554`, `6fd558`).
    PrepareFrame,
    NewFrame,
    Clear,
    /// `FUN_00448df0` (present/swap).
    Present,
    /// `RaceRender` (`0x4584a0`).
    Draw,
    /// `RaceSimulateCars` (`0x47a5e0`).
    SimulateCars,
    /// `(*DAT_004bc640)()`.
    PosStep,
    VolumeSound,
    /// `sound_SetVolume(v/100)` from the pause menu (`0x4726d0`/`0x472740`): the volume of the
    /// effects.
    AdjustVolume(u32),
    /// `com_SetVolume(v/100)` from the pause menu (`0x4727fe`/`0x4728df`): the volume of the
    /// commentary.
    AdjustCommentatorVolume(u32),
    /// The music (CD TRACK, CD MODE, the MUSIC VOLUME bar and the reading when the pause opens).
    Music(crate::music::MusicRequest),
    /// `g_dwSoundPause`.
    PauseSound(bool),
    /// `g_dwComPause`.
    PauseCommentary(bool),
    /// `g_dwComStop`.
    CommentaryStop,
    /// `g_dwComPlay` (`0..=12` marks, `13..=15` the three events).
    Commentary(u8),
    /// `FUN_0044ffb0` with the camera of the player (`0x44190000` if the camera type is 2).
    PlayerCamera {
        tipo2: bool,
    },
    /// `FUN_0044ffb0` with `0x44000000` (branch `4bc81c != 0`).
    FixedCamera,
    /// The fog colour: raw `(channel - 0x10)` of `6fd858/57/55`.
    FogColor([i32; 3]),
    /// `g_dwSoundSetListener`.
    Listener(Listener),
    /// The loop that sets `puVar8[0x3d]` in the objects.
    ObjectLights,
    ShowEngineScreen(u8),
    WaitFrameEnd,
    DiagnosticsBars,
    PlaySound,
    /// `by_dll` = `6ea9b4 == 1 && 6eac00 == 0` (`WriteFrame` of the DLL), otherwise
    /// `GfxAviFrameCapture`.
    CaptureAvi {
        by_dll: bool,
    },
    /// `6c9fd0 = 0` (only with the door).
    ExitToFrontend,
    /// `RaceTeardown()` (idempotent).
    Teardown,
}

/// The state of `RaceFrame` that does not belong to `Race` (`DAT_...` names in comments).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, bevy::prelude::Resource)]
pub struct FrameState {
    pub session_kind: i32, // 6ea98c
    pub sub_kind: i32,       // 6ea990
    pub wait_net: bool, // 6eae44 == 2
    pub engine_screen: bool, // 6c15dc
    pub only_drawing: bool,
    pub pause: bool,         // 706255
    pub stopped: bool,        // 706254
    pub c15c4: bool,         // 6c15c4
    pub door: bool,         // 6c9fa4
    pub exit_requested: bool,  // 6ee0cc
    /// The NO of "continue?" (`0x451b63`) set `DAT_006eacf8 = -1` in this frame.
    pub order_6eacf8_to_minus_1: bool,
    pub state_to_zero: bool,
    pub demo: bool,          // 4bc80c
    pub sub_replay: bool,    // 4bc816
    pub end: bool,           // 9fe42c
    pub counter_end: i32,   // 9fe430
    /// The player finished the last lap (`CarGateHit`: `car+0x513 = 1`, `9fe42c = 1`). Set by the
    /// host.
    pub arrival: bool,
    /// The player runs on the AI's automatic pilot (`car+0x55c = DAT_004bc7fc`).
    pub automatic_driver: bool,
    /// The final time enters the top 6 of the class (`FUN_0042d950`).
    pub arrival_enters_in_top6: bool,
    /// `DAT_004bd998` (low byte of slot 0): the player gave up (RETIRE / END PRACTICE,
    /// `FUN_00472620`).
    pub abandoned: bool,
    /// At `t == 300`, open the name entry (`(*DAT_006c1a70)()`).
    pub name_request: bool,
    pub c68c9f4: i32,            // 68c9f4
    pub clear_end: bool,         // 6c9f54
    pub armed_esc: bool,        // 6ee0b7
    pub menu_armed_pause: bool,
    /// Pause menu (page/item, `9fd680/684`; `pause_menu.rs`).
    pub menu: crate::pause_menu::MenuPause,
    /// Up/down/confirm keys in the previous frame (edge).
    pub menu_keys: [bool; 5],
    /// The race volumes in 0..100 (effects, commentary, music: `0x6eac10/14/18 * 100`), which the
    /// pause menu changes.
    pub sound_volumes: [u32; 3],
    pub exit_menu: bool,           // 9fd6cc
    pub menu_sel: u8,               // 4a929c
    pub active_intro: bool,          // 4a92c5
    /// Esc in the opening of the 24 Hours asked for `6c1a74 = 0` (`0x45124b`); whoever runs the
    /// list spends it.
    pub count_to_zero: bool,
    pub intro_mode: i32,            // 4a939c
    pub has_player: bool,          // 4bd988 != 0
    pub camera_kind_player: u8,    // *(4bd988 + 0x26e4)
    pub kind_current_camera: u8,      // *(4bc634 + 0x26e4)
    pub count: i32,              // 4bcf64
    pub c828: i32,                  // 4bc828
    pub drawing_frames: i32, // 6fd860
    pub cam_a: i32,                 // 6eae3c (42..=150)
    pub cam_b: i32,                 // 6eae40 (630..=900)
    pub cam_pub_a: i32,             // 4bc644
    pub cam_pub_b: i32,             // 4bc638
    pub scancodes_camera: [u8; 4],  // 6ea27f, 6ea280, 6ea282, 6ea281
    pub hour: i32,                  // 7062e0
    pub start_hour: i32,           // 70625c
    pub last_light: i32,            // 6fe180
    pub weather_interval: i32,       // a281b0
    pub fog: bool,             // 706354
    pub rgb_fog: [u8; 3],      // 6fd858, 6fd857, 6fd855
    pub elapsed: i32,             // 6ee0d4
    pub milestones: [bool; 13],         // 4a934e …
    pub events: [bool; 3],         // 4a936e, 4a936d, 4a936c
    pub milestone_a: i32,               // 4bc810
    pub milestone_b: i32,               // 4bc804
    pub vsync: bool,                // 6ee0d8 == 1
    pub bars: bool,               // 6ee0b8
    pub without_present: bool,       // 4a9390 != 0
    pub active_avi: bool,            // 6c9b54
    pub avi_every: u32,              // 6ee0b0
    pub avi_by_dll: bool,         // 6ea9b4 == 1 && 6eac00 == 0
    pub acum_x: i32,                // 6ee0e4
    pub acum_y: i32,                // 6ee0e0
    pub width: i32,               // round(6ee088)
    pub height: i32,                // round(6c9f88)
    pub free_camera: bool,         // 6ee0dc
    pub cam_rot: i32,               // 4bc648
    pub cam_64c: i32,               // 4bc64c
    pub cam_63c: i32,               // 4bc63c
    pub camera_car: i32,
    pub n_cars: i32,              // 6c235c
    pub scroll: i32,               // 4a9388
    /// The `4a9388` with which `FUN_0040be20` drew this frame (before the `+= 2` and the keys).
    pub drawn_scroll: i32,
    pub flag_scroll: bool,         // 4a9353
    /// `DAT_006c9f98`: the width of the HUD screen (`race_hud_bevy::hud_width`; 0 = 640).
    pub hud_width: i32,
    pub return_request: bool,        // 4a9335
    pub flags_814_815: [bool; 2],   // 4bc814, 4bc815
    pub some_key: bool,         // 6ee1f0
    pub some_button: bool,          // 6ee0c1
    pub esq: bool,                  // 6ee0c4
    pub dir: bool,                  // 6ee0c0
    pub top: bool,                 // 6ee0c2
    pub low: bool,                // 6ee0c3
    /// `6ee0d1 == 0` (`RaceTeardown` already ran; the setup starts with `false`).
    pub unmounted: bool,
    /// The track number (`6eac30`, 1..=40); the teardown normalises `> 0x14`.
    pub track: i32,
    /// `6eaddc` (set to 1 by the teardown).
    pub dirty_sky: bool,
}

/// Per-frame system of the race: reads the Bevy keyboard into the `Device` of the engine.
pub fn read_frame_input(
    keys: bevy::prelude::Res<bevy::prelude::ButtonInput<bevy::prelude::KeyCode>>,
    input: Option<bevy::prelude::ResMut<FrameInput>>,
    controller: Option<bevy::prelude::ResMut<crate::controller::ControllerOn>>,
    state: Option<bevy::prelude::Res<FrameState>>,
    steering_wheel: Option<bevy::prelude::Res<crate::steering_wheel::SteeringWheelOn>>,
) {
    let Some(mut input) = input else {
        return;
    };
    let mut d = lm24_engine::input::Device::new();
    for t in keys.get_pressed() {
        if let Some(sc) = crate::menus::key_scancode(*t) {
            d.load_key(sc);
        }
    }
    // The DS4 (improvement): its buttons and left stick come in as the joystick of the original.
    let in_pause = state.is_some_and(|e| e.pause);
    if let Some(mut c) = controller {
        c.follow_pause(in_pause);
        if let Some(l) = c.race_reading() {
            l.load_in_device(&mut d);
            if in_pause {
                l.load_in_pause(&mut d);
            }
            if l.buttons[crate::controller::OPTIONS_BUTTON] {
                d.load_key(0x01);
            }
        }
    }
    if let Some(v) = steering_wheel.as_deref() {
        v.load_in_screens(&mut d);
    }
    *input = FrameInput::from_device(&d);
}

/// What the app knows when the race is set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MountingData {
    /// `RaceSession::session_kind` (`6ea98c`); 0 without a menu (`LM24_NO_MENUS`).
    pub session_kind: i32,
    /// the hour of the world weather (`7062e0`).
    pub hour: i32,
    /// `1 + race.ia.len()` (`6c235c`).
    pub n_cars: i32,
    /// `Choice::from_menu` (`6c9fa4`: the race came from the door of the menu).
    pub door: bool,
}

impl FrameState {
    /// The view of the teardown over the frame state (`loaded` = `6ee0d1 != 0`).
    pub fn mounted(&self) -> MountedState {
        MountedState {
            loaded: !self.unmounted,
            track_number: self.track,
            dirty_sky: self.dirty_sky,
        }
    }

    /// Gives the result of [`unmount`] back to the frame state.
    pub fn mounted_guard(&mut self, m: MountedState) {
        self.unmounted = !m.loaded;
        self.track = m.track_number;
        self.dirty_sky = m.dirty_sky;
    }

    /// The initial state of a race that was set up. Fills only what the app has; the rest keeps its
    /// initial value.
    pub fn from_mounting(d: MountingData) -> Self {
        FrameState {
            session_kind: d.session_kind,
            hour: d.hour,
            n_cars: d.n_cars,
            door: d.door,
            has_player: true,
            ..Default::default()
        }
    }
}

type P = FrameRequest;

/// The top branch of a `RaceFrame`. Only the decision; the effects are in [`frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameBranch {
    /// `6ea98c == 7 && 6eae44 == 2`: only `GameNetLoop(0,0)` and return.
    Net,
    /// `6c15dc == 0 && 4bc81c == 0`: the race (tail included).
    Race,
    /// `6c15dc == 0 && 4bc81c != 0`: fixed camera (no sound and no axes).
    FixedCamera,
    /// `6c15dc != 0`, types 1..=5 (race menus / intro).
    MenusEngineScreen,
    /// `6c15dc != 0`, types 9..=11 (scrolling list).
    ListEngineScreen,
    /// `6c15dc != 0`, another type: `RaceTeardown`.
    OutputEngineScreen,
}

/// Decides the top branch without running effects or changing the state.
pub fn decide_branch(e: &FrameState) -> FrameBranch {
    if e.session_kind == 7 && e.wait_net {
        return FrameBranch::Net;
    }
    if e.engine_screen {
        return match e.session_kind {
            1..=5 => FrameBranch::MenusEngineScreen,
            9..=11 => FrameBranch::ListEngineScreen,
            _ => FrameBranch::OutputEngineScreen,
        };
    }
    if e.only_drawing {
        FrameBranch::FixedCamera
    } else {
        FrameBranch::Race
    }
}

fn player_camera(l: &mut Vec<P>, e: &mut FrameState) {
    if e.session_kind != 8 {
        l.push(P::PlayerCamera {
            tipo2: e.camera_kind_player == 2,
        });
        e.kind_current_camera = e.camera_kind_player;
    }
}

fn steps_of_resumes(l: &mut Vec<P>, e: &mut FrameState) {
    if e.session_kind == 5 {
        for _ in 0..STEPS_OF_RESUMES {
            l.push(P::SimulateCars);
            e.c828 -= 1;
        }
    }
}

fn exit(l: &mut Vec<P>, e: &mut FrameState) {
    if e.door {
        e.state_to_zero = true;
        l.push(P::ExitToFrontend);
    }
    l.push(P::Teardown);
}

// The arrival, `FUN_0041d1e0`.

/// Frames of the rise of the banner's alpha (`0x49a588` = 15.0).
pub const BANNER_ARRIVAL_FRAMES: i32 = 15;
/// First and last `t` of the fade to black (alpha `(t - 250)/50 * 255`).
pub const ARRIVAL_DARKENS_OF: i32 = 251;
pub const ARRIVAL_DARKENS_UNTIL: i32 = 299;
/// The `t` of the decision (10 s at 30 Hz).
pub const DECISION_ARRIVAL: i32 = 300;

/// The scale (0..=1) of the banner `FUN_0041b5b0` (`FUN_0041d1e0` `0x41d3ba..0x41d3ed`).
pub fn arrival_banner_scale(t: i32) -> f32 {
    if t < BANNER_ARRIVAL_FRAMES {
        t.max(0) as f32 / BANNER_ARRIVAL_FRAMES as f32
    } else {
        1.0
    }
}

/// The alpha of the banner: `SetAlpha(1, 0xc8)` around `FUN_0041b5b0` (normal blending).
pub const BANNER_ARRIVAL_ALPHA: u8 = 0xc8;
/// The colour of the banner glyphs (`FUN_0048f1a0(..., 0xff, 0x32, 0, ...)`).
pub const BANNER_ARRIVAL_COLOR: (u8, u8, u8) = (0xff, 0x32, 0);
/// The `y` of the WINNER line and of the suffix (`0xaf`) and that of the position number (`0xb4`).
const ARRIVAL_Y_WINNER: i32 = 0xaf;
const ARRIVAL_Y_NUMBER: i32 = 0xb4;

/// A text of the banner, for `FUN_0048f1a0` (centred at `(x, y)`, enlarged by `factor` in Q12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerText {
    pub text: String,
    pub font: crate::race_hud::HudFont,
    pub x: i32,
    pub y: i32,
    pub factor: i32,
}

/// The arrival banner (`FUN_0041b5b0`), with the `scale` of [`arrival_banner_scale`]: WINNER, or
/// the position with its suffix.
#[allow(clippy::too_many_arguments)]
pub fn arrival_banner(
    session: i32,
    abandoned: bool,
    position: i32,
    language: u8,
    scale: f32,
    (cx, cy): (i32, i32),
    number_width: impl Fn(&str) -> i32,
    number_font_line: i32,
) -> Vec<BannerText> {
    use crate::race_hud::{label, HudFont, END_TEXT_QUALIFYING, RETIRED_TEXT, WINNER_TEXT};
    let trunc = |v: f32| crate::qualifying::truncation_494d90(f64::from(v)).unwrap_or(0);
    let f1 = trunc(scale * 4096.0);
    let big = |table: &'static [&'static str; 6], y| BannerText {
        text: label(table, language).to_string(),
        font: HudFont::Stopwatch,
        x: cx,
        y,
        factor: f1,
    };
    if (9..=11).contains(&session) {
        return vec![big(&END_TEXT_QUALIFYING, cy - 5)];
    }
    if abandoned {
        return if session != 0 { vec![big(&RETIRED_TEXT, cy - 5)] } else { Vec::new() };
    }
    if position == 1 {
        return vec![big(&WINNER_TEXT, ARRIVAL_Y_WINNER)];
    }
    let number = position.to_string();
    let f2 = trunc(scale * 8192.0);
    let mut v = vec![BannerText {
        text: number.clone(),
        font: HudFont::Arrows,
        x: cx,
        y: ARRIVAL_Y_NUMBER,
        factor: f2,
    }];
    if language == 0 {
        let w = number_width(&number);
        let x = (trunc(w as f32 * scale * 8192.0) >> 12) + cx;
        let y = (trunc(scale * number_font_line as f32 * 8192.0) >> 14) + ARRIVAL_Y_WINNER;
        let suffix = match position {
            1 | 21 | 31 | 41 => "ST",
            2 | 22 | 32 | 42 => "ND",
            3 | 23 | 33 | 43 => "RD",
            _ => "TH",
        };
        v.push(BannerText { text: suffix.into(), font: HudFont::Stopwatch, x, y, factor: f2 });
    }
    v
}

/// The line of the commentator in the 1st frame of the arrival (`FUN_0041d1e0` with `t == 0`,
/// `g_dwComPlay`).
pub fn arrival_line(session: i32, abandoned: bool, position: i32) -> Option<u32> {
    if abandoned {
        return None;
    }
    match (session, position) {
        (1 | 2, 1..=8) => Some(position as u32 + 0x6c),
        (3 | 4, 1) => Some(0xb5),
        (3 | 4, 2) => Some(0xb6),
        (3 | 4, 3) => Some(0xb7),
        (5, 1) => Some(0xb1),
        (5, 2 | 3) => Some(0xb0),
        (5, _) => Some(0xaf),
        _ => None,
    }
}

/// Alpha (0..=255) of the full-screen black rectangle (`FUN_0041d1e0`, `FUN_00494d20` = floor).
pub fn arrival_darkening_alpha(t: i32) -> u8 {
    if (ARRIVAL_DARKENS_OF..=ARRIVAL_DARKENS_UNTIL).contains(&t) {
        ((t - 250) as f32 / 50.0 * 255.0) as u8
    } else if t == DECISION_ARRIVAL {
        255
    } else {
        0
    }
}

/// What the host draws instead of the HUD while the arrival runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrivalScreen {
    /// The scale of the banner ([`arrival_banner_scale`]).
    pub banner_scale: f32,
    pub darkening: u8,
}

/// `Some` while the arrival screen replaces the HUD (`end && arrival`, still in the race).
pub fn arrival_screen(e: &FrameState) -> Option<ArrivalScreen> {
    if e.end && e.arrival && !e.engine_screen {
        Some(ArrivalScreen {
            banner_scale: arrival_banner_scale(e.counter_end),
            darkening: arrival_darkening_alpha(e.counter_end),
        })
    } else {
        None
    }
}

/// What happens at `t == 300`, by session type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrivalDecision {
    /// Types 0 and 3 to 5 with the time in the top 6: name entry (`DAT_006c1a70`).
    NameInput,
    /// Types 0 and 3 to 5 without a record, or 9/10/11: `DAT_006c15dc = 1` (the engine screen).
    ExitToFrontend,
    /// Types 1/2 that finished: the replay of the event ([`crate::replay`]).
    Repeat,
    /// Types 1/2 with `DAT_004bd998` (gave up): `6c9fd0 = 0` (`0x41d4cb`), no screen.
    ExitAlready,
    /// Other sessions: nothing.
    Nothing,
}

/// In types 1/2 the original calls `FUN_0040e920` and starts the replay of the event (`4bc816 =
/// 1`).
pub fn arrival_decision(
    session_kind: i32,
    enter_in_top6: bool,
    abandoned: bool,
) -> ArrivalDecision {
    match session_kind {
        1 | 2 if abandoned => ArrivalDecision::ExitAlready,
        1 | 2 => ArrivalDecision::Repeat,
        0 | 3..=5 if enter_in_top6 => ArrivalDecision::NameInput,
        0 | 3..=5 | 9..=11 => ArrivalDecision::ExitToFrontend,
        _ => ArrivalDecision::Nothing,
    }
}

/// The end of the demonstration (the type 8 branch of the HUD `FUN_00406f00` `0x4080eb`, inside
/// `RaceRender`).
fn demo_end_step(l: &mut Vec<P>, e: &mut FrameState) {
    if e.session_kind != 8 || !e.end {
        return;
    }
    if e.counter_end == 300 {
        e.state_to_zero = true;
        l.push(P::ExitToFrontend);
    }
    e.counter_end += 1;
}

/// One frame of the arrival (after drawing): automatic pilot, `t` goes up by 1, and at `t == 300`
/// it pauses and decides.
fn arrival_step(l: &mut Vec<P>, e: &mut FrameState) {
    if !(e.end && e.arrival) || e.engine_screen {
        return;
    }
    e.automatic_driver = true; // car+0x55c = DAT_004bc7fc
    // The line of `t == 0` ([`arrival_line`]) is spoken by the HUD, which has the position.
    if e.counter_end == DECISION_ARRIVAL {
        l.push(P::PauseSound(true));
        l.push(P::PauseCommentary(true));
        match arrival_decision(e.session_kind, e.arrival_enters_in_top6, e.abandoned) {
            ArrivalDecision::NameInput => {
                l.push(P::Function(0x40e920));
                l.push(P::Function(0x42d950));
                e.name_request = true;
            }
            ArrivalDecision::ExitToFrontend => {
                // `0x40e920` also in 9/10/11 (`0x41d4b9`); `FUN_0042d950` only in the others.
                l.push(P::Function(0x40e920));
                if e.session_kind <= 5 {
                    l.push(P::Function(0x42d950));
                }
                e.engine_screen = true; // DAT_006c15dc = 1
                if (9..=11).contains(&e.session_kind) {
                    e.scroll = 0; // 0x41d4b3
                }
            }
            ArrivalDecision::Repeat => {
                // `SoundPause(0)`; the commentator stays silent (`ComPause(1)`).
                l.push(P::Function(0x40e920));
                l.push(P::PauseSound(false));
                e.sub_replay = true;
                e.end = false;
                e.arrival = false;
                e.automatic_driver = false;
            }
            ArrivalDecision::ExitAlready => {
                e.state_to_zero = true;
                l.push(P::ExitToFrontend);
            }
            ArrivalDecision::Nothing => {}
        }
    }
    e.counter_end += 1;
}

/// One call = one `RaceFrame` (`0x450aa0`). `draw` = `RandModulo` (used only where the original
/// calls it).
pub fn frame(
    e: &mut FrameState,
    i: &FrameInput,
    draw: &mut dyn FnMut() -> i32,
) -> Vec<FrameRequest> {
    let mut l = vec![P::Input];
    let branch = decide_branch(e);
    if branch == FrameBranch::Net {
        l.push(P::Net);
        return l;
    }
    // the simple signals
    e.some_key = i.keys.iter().any(|&t| t);
    e.some_button = i.buttons.iter().any(|&b| b);
    (e.esq, e.dir, e.top, e.low) = axis_signs(i.axis_x, i.axis_y);

    match branch {
        FrameBranch::Net => {}
        FrameBranch::MenusEngineScreen
        | FrameBranch::ListEngineScreen
        | FrameBranch::OutputEngineScreen => engine_screen(&mut l, e, i),
        // l. 521–535
        FrameBranch::FixedCamera => fixed_camera(&mut l, e),
        FrameBranch::Race => race_branch(&mut l, e, i, draw),
    }
    l
}

fn fixed_camera(l: &mut Vec<P>, e: &mut FrameState) {
    l.extend([
        P::FixedCamera,
        P::PosStep,
        P::NewFrame,
        P::Clear,
        P::Function(0x459550),
        P::Function(0x40a780),
        P::Present,
        P::Function(0x451fe0),
    ]);
    e.c828 += 1;
}

/// The real effects of each request of the frame; the `App` implements them, the test records them.
pub trait FrameEffects {
    fn input(&mut self);
    fn net(&mut self);
    fn frame_count(&mut self);
    fn call_function(&mut self, address: u32);
    fn prepare_frame(&mut self);
    fn new_frame(&mut self);
    fn clear(&mut self);
    fn present(&mut self);
    fn draw(&mut self);
    fn simulate_cars(&mut self);
    fn pos_step(&mut self);
    fn volume_sound(&mut self);
    /// `sound_SetVolume(v / 100)` (volume of the effects changed in the pause menu).
    fn adjust_volume(&mut self, _percentage: u32) {}
    /// `com_SetVolume(v / 100)` (volume of the commentary changed in the pause menu).
    fn adjust_commentator_volume(&mut self, _percentage: u32) {}
    /// A request to the music (`crate::music`).
    fn music(&mut self, _p: crate::music::MusicRequest) {}
    fn pause_sound(&mut self, pause: bool);
    fn pause_commentary(&mut self, pause: bool);
    fn commentary_stop(&mut self);
    fn commentary(&mut self, index: u8);
    fn player_camera(&mut self, tipo2: bool);
    fn fixed_camera_viewport(&mut self);
    fn fog_color(&mut self, channels: [i32; 3]);
    fn listener(&mut self, origin: Listener);
    fn object_lights(&mut self);
    fn show_engine_screen(&mut self, kind: u8);
    fn wait_frame_end(&mut self);
    fn diagnostics_bars(&mut self);
    fn play_sound(&mut self);
    fn capture_avi(&mut self, by_dll: bool);
    fn exit_to_frontend(&mut self);
    fn teardown(&mut self);
}

pub fn execute_frame<E: FrameEffects>(list: &[P], effects: &mut E) {
    for p in list {
        match p {
            P::Input => effects.input(),
            P::Net => effects.net(),
            P::FrameCount => effects.frame_count(),
            P::Function(a) => effects.call_function(*a),
            P::PrepareFrame => effects.prepare_frame(),
            P::NewFrame => effects.new_frame(),
            P::Clear => effects.clear(),
            P::Present => effects.present(),
            P::Draw => effects.draw(),
            P::SimulateCars => effects.simulate_cars(),
            P::PosStep => effects.pos_step(),
            P::VolumeSound => effects.volume_sound(),
            P::AdjustVolume(v) => effects.adjust_volume(*v),
            P::AdjustCommentatorVolume(v) => effects.adjust_commentator_volume(*v),
            P::Music(m) => effects.music(*m),
            P::PauseSound(b) => effects.pause_sound(*b),
            P::PauseCommentary(b) => effects.pause_commentary(*b),
            P::CommentaryStop => effects.commentary_stop(),
            P::Commentary(c) => effects.commentary(*c),
            P::PlayerCamera { tipo2 } => effects.player_camera(*tipo2),
            P::FixedCamera => effects.fixed_camera_viewport(),
            P::FogColor(c) => effects.fog_color(*c),
            P::Listener(o) => effects.listener(*o),
            P::ObjectLights => effects.object_lights(),
            P::ShowEngineScreen(t) => effects.show_engine_screen(*t),
            P::WaitFrameEnd => effects.wait_frame_end(),
            P::DiagnosticsBars => effects.diagnostics_bars(),
            P::PlaySound => effects.play_sound(),
            P::CaptureAvi { by_dll } => effects.capture_avi(*by_dll),
            P::ExitToFrontend => effects.exit_to_frontend(),
            P::Teardown => effects.teardown(),
        }
    }
}

fn engine_screen(l: &mut Vec<P>, e: &mut FrameState, i: &FrameInput) {
    match e.session_kind {
        1..=5 => {
            l.extend([
                P::NewFrame,
                P::Clear,
                P::Function(0x405840),
                P::Present,
                P::Function(0x4521d0),
            ]);
            l.insert(l.len() - 5, P::ShowEngineScreen(e.session_kind as u8));
        }
        9..=11 => {
            l.extend([
                P::ShowEngineScreen(e.session_kind as u8),
                P::NewFrame,
                P::Clear,
                P::Function(0x40c200),
                P::Present,
            ]);
            scroll_grid_list(e);
            if i.t(key::LOW_MENU) || e.low {
                e.flag_scroll = true;
                if e.scroll < ((e.n_cars + 1) >> 1) * 400 {
                    e.scroll += 5;
                }
            }
            if i.t(key::MENU_TOP) || e.top {
                e.flag_scroll = true;
                if (screen_width(e) >> 1) < e.scroll {
                    e.scroll -= 5;
                }
            }
            if e.return_request || i.t(key::ESC) || i.t(key::CONFIRM) || e.some_button {
                e.session_kind = match e.session_kind {
                    9 => 3,
                    10 => 4,
                    _ => 5,
                };
                e.engine_screen = false;
                e.end = false;
                e.flags_814_815 = [false, false];
                l.push(P::Function(0x4668a0));
                l.push(P::PauseSound(false));
                l.push(P::PauseCommentary(false));
                e.return_request = false;
                e.flag_scroll = false;
            }
        }
        _ => exit(l, e),
    }
}

/// `DAT_006c9f98`: the screen width used in the sums of the HUD.
fn screen_width(e: &FrameState) -> i32 {
    e.hud_width.max(crate::pit_panel::SCREEN.0)
}

/// What `FUN_0040be20` does to the scroll of the grid list when drawing: without keys (`4a9353 ==
/// 0`) it moves 2 per frame and, with every car out on the left, asks to leave (`4a9335 = 1`).
fn scroll_grid_list(e: &mut FrameState) {
    e.drawn_scroll = e.scroll;
    if e.flag_scroll {
        return;
    }
    if e.scroll >= crate::screen_9_11::scroll_end(e.n_cars, screen_width(e)) {
        e.return_request = true;
    }
    e.scroll += 2;
}

/// `FUN_00472620` (YES / RETIRE FROM RACE `0x472db0` / END PRACTICE `0x472dc0`): the car of the
/// player goes to the AI (`car+0x55c = DAT_004bc7fc`, `+0x514 = 1`), the pause closes (`0x706255 =
/// 0`, page/item 0), `9fe42c = 1`, `9fe430 = 0`, `SoundPause(0)`/`ComPause(0)` and `DAT_004bd998 =
/// 1`. `FUN_0041d1e0` then runs (here: `arrival`).
/// `DAT_006eacf8 = -1` (`0x4726b7`): the race does not count for the cup. The best lap (`car+0x1e88
/// -> 0x4bc618`) is copied by the caller (`BranchesInRace::best_in_end`).
pub(crate) fn remove_from_race(l: &mut Vec<P>, e: &mut FrameState) {
    e.order_6eacf8_to_minus_1 = true;
    e.automatic_driver = true;
    e.pause = false;
    e.end = true;
    e.counter_end = 0;
    e.arrival = true;
    e.abandoned = true;
    l.push(P::PauseSound(false));
    l.push(P::PauseCommentary(false));
    println!(
        "retire: FUN_00472620 (session type {}): the AI drives, end = 1, counter 0",
        e.session_kind
    );
}

/// END QUALIFYING (`0x472cc0`/`0x472d10`/`0x472d60`, the same code): `SoundPause(0)`,
/// `ComPause(0)`, the AI drives (`car+0x55c = DAT_004bc7fc`), `9fe42c = 1`, `706255 = 0` and
/// `DAT_004bd998 = 1`. Without the `9fe430 = 0`, the `+0x514`, the `6eacf8` and the copies of
/// [`remove_from_race`].
pub(crate) fn finish_qualifying(l: &mut Vec<P>, e: &mut FrameState) {
    l.push(P::PauseSound(false));
    l.push(P::PauseCommentary(false));
    e.automatic_driver = true;
    e.end = true;
    e.arrival = true;
    e.pause = false;
    e.abandoned = true;
    println!(
        "end of qualifying: 0x472cc0 (session type {}): the AI drives, end = 1",
        e.session_kind
    );
}

fn resume_from_pause(l: &mut Vec<P>, e: &mut FrameState) {
    e.pause = false;
    e.armed_esc = false;
    e.menu_armed_pause = false;
    l.push(P::PauseSound(false));
    l.push(P::PauseCommentary(false));
    // *Pause Music* improvement: the music goes on (only if `OpenPause` paused it).
    l.push(P::Music(crate::music::MusicRequest::ClosePause));
}

fn race_branch(
    l: &mut Vec<P>,
    e: &mut FrameState,
    i: &FrameInput,
    draw: &mut dyn FnMut() -> i32,
) {
    if e.session_kind == 5 && !e.c15c4 && !e.stopped && !e.pause {
        e.count += 1;
        l.push(P::FrameCount);
    }
    l.push(P::PrepareFrame);

    // the camera keys
    if e.has_player && e.camera_kind_player == 0 {
        let [k_to_more, k_to_minus, k_b_more, k_b_minus] =
            e.scancodes_camera.map(|s| i.t(s as usize));
        if k_to_more {
            e.cam_a = (e.cam_a + 10).min(0x96);
        }
        if k_to_minus {
            e.cam_a = (e.cam_a - 10).max(0x2a);
        }
        if k_b_more {
            e.cam_b = (e.cam_b + 10).min(900);
        }
        if k_b_minus {
            e.cam_b = (e.cam_b - 10).max(0x276);
        }
        e.cam_pub_b = e.cam_b;
        e.cam_pub_a = e.cam_a;
    }

    // In pause: `FUN_00472f80` resumes on the edge of the pause key with `6ee0b5 != 0`;
    // `DoUserPauseMenu` handles the rest.
    if e.pause {
        let esc = i.t(key::ESC);
        if e.menu_armed_pause && esc {
            e.menu_armed_pause = false;
            if e.menu.key(crate::pause_menu::Key::Pause) == crate::pause_menu::Output::Resume {
                resume_from_pause(l, e);
            }
        } else if !e.menu_armed_pause && !esc {
            e.menu_armed_pause = true;
        }
        if e.pause {
            use crate::pause_menu::{Output, Key};
            let now = [
                i.t(key::TOP_ARROW),
                i.t(key::LOW_ARROW),
                i.t(key::CONFIRM),
                i.t(key::ESQ_ARROW),
                i.t(key::DIR_ARROW),
            ];
            // `FUN_00472f80`: each key counts on its edge (`9fd6a0..9c` keep the previous one),
            // except left/right on the volumes.
            let repeat = e.menu.arrows_repeat();
            let before = e.menu_keys;
            let mut active = [false; 5];
            for k in 0..5 {
                if repeat && k >= 3 {
                    active[k] = now[k];
                } else {
                    active[k] = now[k] && !before[k];
                    e.menu_keys[k] = now[k];
                }
            }
            let chosen = [
                Key::GoUp,
                Key::GoDown,
                Key::Confirm,
                Key::Left,
                Key::Right,
            ]
            .into_iter()
            .zip(active)
            .find(|&(_, a)| a)
            .map(|(t, _)| t);
            if let Some(t) = chosen {
                {
                    match e.menu.key(t) {
                        Output::Resume => resume_from_pause(l, e),
                        Output::Restart => {
                            resume_from_pause(l, e);
                            l.push(P::Function(0x4668a0));
                        }
                        Output::Volume { item, value } => {
                            e.sound_volumes[item as usize] = value;
                            // The effects: `sound_SetVolume`; the music: `cd_SetVolume(v / 100)`
                            // (`0x4728f0`); the commentary: `com_SetVolume`.
                            match item {
                                0 => l.push(P::AdjustVolume(value)),
                                1 => l.push(P::AdjustCommentatorVolume(value)),
                                2 => l.push(P::Music(crate::music::MusicRequest::Volume(value))),
                                _ => {}
                            }
                        }
                        Output::CdStrip { go_up } => {
                            l.push(P::Music(crate::music::MusicRequest::Strip { go_up }))
                        }
                        Output::CdMode { go_up } => {
                            l.push(P::Music(crate::music::MusicRequest::Mode { go_up }))
                        }
                        Output::Finish(crate::pause_menu::Action::Remove(_)) => {
                            remove_from_race(l, e)
                        }
                        Output::Finish(crate::pause_menu::Action::QualifyingEnd(_)) => {
                            finish_qualifying(l, e)
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // the pause / Esc
    if !e.pause {
        let esc = i.t(key::ESC);
        if !e.armed_esc {
            if !esc {
                e.armed_esc = true;
            }
        } else if esc && !e.exit_menu {
            if e.sub_kind == 1 || e.sub_kind == 2 {
                e.state_to_zero = true;
                l.push(P::ExitToFrontend);
            } else if !e.sub_replay {
                if !e.end {
                    if !e.active_intro || e.intro_mode != 1 {
                        if e.session_kind == 8 {
                            e.end = true;
                        } else if !e.demo {
                            e.pause = true;
                            // `DoUserPauseMenu` 0x472060, 1st frame (`6ee0b9`): the page by the
                            // mode `6ea98c`.
                            e.menu = crate::pause_menu::MenuPause::open_with_volumes(
                                e.session_kind.max(0) as u32,
                                e.sound_volumes,
                            );
                            println!(
                                "pause: session type {} -> page {} ({:?}); volumes {:?}",
                                e.session_kind,
                                e.menu.page,
                                crate::pause_menu::language_section(
                                    crate::pause_menu::title(e.menu.page),
                                    0
                                ),
                                e.sound_volumes
                            );
                            l.push(P::PauseSound(true));
                            l.push(P::PauseCommentary(true));
                            // When it opens, `DoUserPauseMenu` reads again the total and the track
                            // of the CD (`0x472105..0x472110`).
                            l.push(P::Music(crate::music::MusicRequest::OpenPause));
                        }
                    } else {
                        // leaves the intro with Esc: hook of the branch + the 161 steps
                        e.active_intro = false;
                        l.push(P::VolumeSound);
                        e.armed_esc = false;
                        l.push(P::CommentaryStop);
                        player_camera(l, e);
                        // `0x45124b`: only Esc sets `6c1a74` to 0; the button (`0x4513f7`) does
                        // not.
                        e.count_to_zero = e.session_kind == 5;
                        steps_of_resumes(l, e);
                    }
                } else if e.counter_end < 0xfa {
                    e.counter_end = 0xfa;
                }
            } else if e.c68c9f4 > 0 {
                l.push(P::Function(0x47b430));
            }
        }
    }
    // skips the intro with a button/confirm
    if e.active_intro && e.intro_mode == 1 && (e.some_button || i.t(key::CONFIRM)) {
        e.armed_esc = false;
        e.active_intro = false;
        l.push(P::CommentaryStop);
        player_camera(l, e);
        steps_of_resumes(l, e);
    }
    if e.session_kind == 8 && e.drawing_frames > 18000 {
        e.end = true;
    }
    if e.demo {
        l.push(P::Function(0x40b7f0));
    }

    if !e.stopped && !e.pause {
        normal_step(l, e, draw);
    } else {
        // draw only
        l.push(P::NewFrame);
        if !e.active_intro {
            l.push(P::Function(0x4669e0));
            l.push(P::PosStep);
            l.push(P::Function(0x47a3f0));
        }
        l.push(P::Draw);
    }

    arrival_step(l, e);
    demo_end_step(l, e);

    // the exit menu
    if e.exit_menu {
        l.push(P::Function(0x4026e0));
        if (i.t(key::MENU_ESQ) || e.esq) && e.menu_sel == 1 {
            e.menu_sel = 0;
        }
        if (i.t(key::MENU_DIR) || e.dir) && e.menu_sel == 0 {
            e.menu_sel = 1;
        }
        if i.t(key::CONFIRM) || e.some_button {
            if e.menu_sel == 0 {
                e.stopped = false;
                e.exit_menu = false;
                l.push(P::Function(0x4668a0));
                e.free_camera = false;
            } else if e.menu_sel == 1 {
                // `0x451b63..0x451b77`: `6eacf8 = -1`, `6ee0cc = 1`, `9fd6cc = 0`.
                e.order_6eacf8_to_minus_1 = true;
                e.exit_requested = true;
                e.exit_menu = false;
            }
        }
    }

    // the tail
    e.acum_x = (e.acum_x + i.delta_x).clamp(0, (e.width - 1).max(0));
    e.acum_y = (e.acum_y + i.delta_y).clamp(0, (e.height - 1).max(0));
    if e.vsync {
        l.push(P::WaitFrameEnd);
    }
    if e.bars {
        l.push(P::DiagnosticsBars);
    }
    l.push(P::PlaySound);
    if !e.without_present {
        l.push(P::Present);
    }
    if e.active_avi && e.avi_every != 0 && (e.drawing_frames as u32) % e.avi_every == 0 {
        l.push(P::CaptureAvi {
            by_dll: e.avi_by_dll,
        });
    }
    let exits = if e.session_kind == 8 || e.session_kind == 7 {
        e.exit_requested || e.some_button
    } else {
        e.exit_requested
    };
    if exits {
        exit(&mut *l, e);
    }
    if e.free_camera {
        free_camera(e, i);
    }
}

fn normal_step(l: &mut Vec<P>, e: &mut FrameState, draw: &mut dyn FnMut() -> i32) {
    l.push(P::Function(0x4669e0));
    if e.hour == 0 {
        e.last_light -= DAY_SECONDS;
    }
    if e.fog {
        l.push(P::FogColor(e.rgb_fog.map(|c| c as i32 - 0x10)));
        if e.weather_interval < e.hour - e.last_light {
            l.push(P::Function(0x48f5c0));
            e.last_light = e.hour;
        }
        l.push(P::Function(0x48f9c0));
    }
    if !e.active_intro {
        l.push(P::SimulateCars);
        l.push(P::PosStep);
    } else {
        // hook of the branches (intro 1 / replay 2)
        match e.intro_mode {
            1 => {
                l.push(P::Function(0x40ddc0));
                l.push(P::Function(0x47a3c0));
            }
            2 => l.push(P::Function(0x40e430)),
            _ => {}
        }
    }
    if e.demo {
        l.push(P::Function(0x4842c0));
    }
    // the listener
    let from_camera = e.session_kind == 8 || e.sub_kind == 1 || e.kind_current_camera == 3 || e.end;
    l.push(P::Listener(if from_camera {
        Listener::Camera
    } else {
        Listener::Car
    }));
    if e.session_kind == 5 {
        commentary(l, e, draw);
    }
    l.push(P::Function(0x429990));
    l.push(P::Function(0x47a3f0));
    l.push(P::NewFrame);
    if e.clear_end {
        e.end = false;
    }
    l.push(P::ObjectLights);
    l.push(P::Draw);
}

fn commentary(l: &mut Vec<P>, e: &mut FrameState, draw: &mut dyn FnMut() -> i32) {
    e.elapsed = e.hour - e.start_hour;
    if e.hour < e.start_hour {
        e.elapsed += DAY_SECONDS;
    }
    for (n, &m) in COMMENTARY_MILESTONES.iter().enumerate() {
        if e.elapsed > m && !e.milestones[n] {
            e.milestones[n] = true;
            l.push(P::Commentary(n as u8));
        }
    }
    if (e.hour - e.milestone_a).abs() < 10 && !e.events[0] {
        e.events[0] = true;
        e.events[1] = false;
        l.push(P::Commentary(13));
    }
    if (e.hour - e.milestone_b).abs() < 10 && !e.events[1] {
        e.events[0] = false;
        e.events[1] = true;
        e.events[2] = false;
        l.push(P::Commentary(14));
    }
    if (e.hour - 0x1c20).abs() < 10 && !e.events[2] {
        e.events = [false, false, true];
        if draw() < 5 {
            l.push(P::Commentary(15));
        }
    }
}

/// The debug camera (`6ee0dc`): only state, no requests.
fn free_camera(e: &mut FrameState, i: &FrameInput) {
    let v = if i.t(key::TURBO_CAMERA) { 20 } else { 10 };
    if i.t(key::CAM_ROT_MINUS) {
        e.cam_rot -= v;
    }
    if i.t(key::CAM_ROT_MORE) {
        e.cam_rot += v;
    }
    if i.t(key::CAM_B_MINUS) {
        e.cam_pub_b -= v;
    }
    if i.t(key::CAM_B_MORE) {
        e.cam_pub_b += v;
    }
    if i.t(key::CAM_TO_MORE) {
        e.cam_pub_a += v;
    }
    if i.t(key::CAM_TO_MINUS) {
        e.cam_pub_a -= v;
    }
    if i.t(key::CAM_RESTORE) {
        e.cam_pub_b = e.cam_b;
        e.cam_pub_a = e.cam_a;
        e.cam_64c = 0;
        e.cam_63c = 0xf0;
        e.cam_rot = 0;
    }
    if e.n_cars > 0 {
        if i.t(key::CAM_SEG_CAR) {
            e.camera_car = (e.camera_car + 1).rem_euclid(e.n_cars);
        }
        if i.t(key::CAM_ANT_CAR) {
            e.camera_car = (e.camera_car - 1).rem_euclid(e.n_cars);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn one_step_leave_from_314159() {
        let mut g = Generator::with_state(SEED);
        assert_eq!(g.next(), 985_103_019, "0x3ab77aab");
    }

    #[test]
    fn default_400_401_is_601_steps() {
        assert_eq!(seed(DEFAULT_STEPS), (2_017_173_067, 416_873_205));
    }

    #[test]
    fn default_values_in_hexadecimal() {
        let (a, b) = seed(400);
        assert_eq!(format!("{a:#x}"), "0x783b9e4b");
        assert_eq!(format!("{b:#x}"), "0x18d8faf5");
    }

    #[test]
    fn leave_from_1001_second_does_not_advance() {
        assert_eq!(seed(1001).1, SEED);
    }

    #[test]
    fn negative_first_does_not_advance() {
        assert_eq!(seed(-1).0, SEED);
    }

    #[test]
    fn generator_never_of_zero_nor_negative() {
        let (mut a, mut b) = seed(DEFAULT_STEPS);
        let mut ga = Generator::with_state(a);
        let mut gb = Generator::with_state(b);
        for this_step in 0..10_000 {
            a = ga.next();
            b = gb.next();
            assert!(
                (1..=0x7fff_fffe).contains(&a),
                "the 1st gave {a} at step {this_step}"
            );
            assert!(
                (1..=0x7fff_fffe).contains(&b),
                "the 2nd gave {b} at step {this_step}"
            );
        }
    }

    #[test]
    fn two_generators_are_independent() {
        let (a, b) = seed(DEFAULT_STEPS);
        assert_ne!(a, b);
    }
}

#[cfg(test)]
mod tests_lf01 {
    use super::*;
    use lm24_engine::input::{Device, AXIS_X, AXIS_Y};

    #[test]
    fn axis_lf01_threshold_is_strict() {
        assert_eq!(axis_signs(-0x800, 0), (false, false, false, false));
        assert_eq!(axis_signs(-0x801, 0), (true, false, false, false));
        assert_eq!(axis_signs(0x800, 0), (false, false, false, false));
        assert_eq!(axis_signs(0x801, 0), (false, true, false, false));
        assert_eq!(axis_signs(0, -0x801), (false, false, true, false));
        assert_eq!(axis_signs(0, 0x801), (false, false, false, true));
    }

    #[test]
    fn input_lf01_conversion() {
        let mut d = Device::with_keys(&[1, 28, 255]);
        d.buttons[31] = true;
        d.buttons[32] = true;
        let d = d.with_axis(AXIS_X, -0x801).with_axis(AXIS_Y, 0x800);
        let e = FrameInput::from_device(&d);
        assert!(e.keys[key::ESC] && e.keys[key::CONFIRM] && e.keys[255]);
        assert_eq!(e.keys.iter().filter(|&&t| t).count(), 3);
        assert!(e.buttons[31]);
        assert_eq!(e.buttons.iter().filter(|&&b| b).count(), 1);
        assert_eq!((e.axis_x, e.axis_y), (-0x801, 0x800));
    }
}

#[cfg(test)]
mod tests_s7 {
    use super::*;

    fn base() -> FrameState {
        FrameState {
            session_kind: 5,
            door: true,
            armed_esc: true,
            width: 640,
            height: 480,
            avi_every: 10,
            n_cars: 4,
            hour: 1000,
            start_hour: 1000,
            milestone_a: 50_000,
            milestone_b: 60_000,
            ..FrameState::default()
        }
    }

    fn run(e: &mut FrameState, i: &FrameInput) -> Vec<P> {
        frame(e, i, &mut || 9)
    }

    #[derive(Default)]
    struct Record(Vec<String>);

    impl FrameEffects for Record {
        fn input(&mut self) {
            self.0.push("input".into())
        }
        fn net(&mut self) {
            self.0.push("net".into())
        }
        fn frame_count(&mut self) {
            self.0.push("count_frame".into())
        }
        fn call_function(&mut self, a: u32) {
            self.0.push(format!("function:{a:x}"))
        }
        fn prepare_frame(&mut self) {
            self.0.push("prepare_frame".into())
        }
        fn new_frame(&mut self) {
            self.0.push("new_frame".into())
        }
        fn clear(&mut self) {
            self.0.push("clear".into())
        }
        fn present(&mut self) {
            self.0.push("present".into())
        }
        fn draw(&mut self) {
            self.0.push("draw".into())
        }
        fn simulate_cars(&mut self) {
            self.0.push("simulate_cars".into())
        }
        fn pos_step(&mut self) {
            self.0.push("after_step".into())
        }
        fn volume_sound(&mut self) {
            self.0.push("sound_volume".into())
        }
        fn pause_sound(&mut self, b: bool) {
            self.0.push(format!("sound_pause:{b}"))
        }
        fn pause_commentary(&mut self, b: bool) {
            self.0.push(format!("commentary_pause:{b}"))
        }
        fn commentary_stop(&mut self) {
            self.0.push("commentary_stop".into())
        }
        fn commentary(&mut self, c: u8) {
            self.0.push(format!("commentary:{c}"))
        }
        fn player_camera(&mut self, t: bool) {
            self.0.push(format!("player_camera:{t}"))
        }
        fn fixed_camera_viewport(&mut self) {
            self.0.push("camera_fixa_viewport".into())
        }
        fn fog_color(&mut self, c: [i32; 3]) {
            self.0.push(format!("fog:{c:?}"))
        }
        fn listener(&mut self, o: Listener) {
            self.0.push(format!("listener:{o:?}"))
        }
        fn object_lights(&mut self) {
            self.0.push("object_lights".into())
        }
        fn show_engine_screen(&mut self, t: u8) {
            self.0.push(format!("engine_screen:{t}"))
        }
        fn wait_frame_end(&mut self) {
            self.0.push("wait_end".into())
        }
        fn diagnostics_bars(&mut self) {
            self.0.push("bars".into())
        }
        fn play_sound(&mut self) {
            self.0.push("play_sound".into())
        }
        fn capture_avi(&mut self, d: bool) {
            self.0.push(format!("avi:{d}"))
        }
        fn exit_to_frontend(&mut self) {
            self.0.push("leave".into())
        }
        fn teardown(&mut self) {
            self.0.push("teardown".into())
        }
    }

    #[test]
    fn runner_follows_fixed_camera_order() {
        let mut e = base();
        let mut l = Vec::new();
        fixed_camera(&mut l, &mut e);
        let mut r = Record::default();
        execute_frame(&l, &mut r);
        assert_eq!(
            r.0,
            [
                "camera_fixa_viewport",
                "after_step",
                "new_frame",
                "clear",
                "function:459550",
                "function:40a780",
                "present",
                "function:451fe0",
            ]
        );
    }

    fn n(l: &[P], p: &P) -> usize {
        l.iter().filter(|x| *x == p).count()
    }

    #[test]
    fn s7_f1_decide_branch_covers_top_branches() {
        use FrameBranch as R;
        let mut e = base();
        assert_eq!(decide_branch(&e), R::Race);
        e.only_drawing = true;
        assert_eq!(decide_branch(&e), R::FixedCamera);
        e.engine_screen = true;
        for (t, r) in [
            (1, R::MenusEngineScreen),
            (5, R::MenusEngineScreen),
            (9, R::ListEngineScreen),
            (11, R::ListEngineScreen),
            (6, R::OutputEngineScreen),
            (8, R::OutputEngineScreen),
        ] {
            e.session_kind = t;
            assert_eq!(decide_branch(&e), r, "type {t}");
        }
        e.session_kind = 7;
        e.wait_net = true;
        assert_eq!(decide_branch(&e), R::Net);
        e.session_kind = 5;
        assert_eq!(decide_branch(&e), R::MenusEngineScreen);
    }

    #[test]
    fn s7_f1_decide_branch_does_not_change_state() {
        let e = base();
        let before = e;
        let _ = decide_branch(&e);
        assert_eq!(e, before);
    }

    #[test]
    fn s7_f1_net_exits_logo() {
        let mut e = base();
        e.session_kind = 7;
        e.wait_net = true;
        let l = run(&mut e, &FrameInput::default());
        assert_eq!(l, [P::Input, P::Net]);
        e.wait_net = false;
        assert!(run(&mut e, &FrameInput::default()).contains(&P::Draw));
    }

    #[test]
    fn s7_f1_signs_and_axes() {
        let mut e = base();
        let mut i = FrameInput::default();
        i.keys[200] = true;
        i.buttons[3] = true;
        i.axis_x = -0x801;
        i.axis_y = 0x800;
        run(&mut e, &i);
        assert!(e.some_key && e.some_button && e.esq && !e.dir);
        assert!(!e.top && !e.low, "exactly 0x800 does not count");
        i.axis_y = 0x801;
        run(&mut e, &i);
        assert!(e.low);
    }

    #[test]
    fn frame_normal_s7_f1_order() {
        let mut e = base();
        let l = run(&mut e, &FrameInput::default());
        let pos = |p: P| l.iter().position(|x| *x == p).unwrap();
        assert_eq!(l[0], P::Input);
        assert!(pos(P::FrameCount) < pos(P::PrepareFrame));
        assert!(pos(P::SimulateCars) < pos(P::PosStep));
        assert!(pos(P::PosStep) < pos(P::NewFrame));
        assert!(pos(P::NewFrame) < pos(P::ObjectLights));
        assert!(pos(P::ObjectLights) < pos(P::Draw));
        assert!(
            pos(P::Draw) < pos(P::PlaySound),
            "the drawing before the tail"
        );
        assert!(pos(P::PlaySound) < pos(P::Present));
        assert_eq!(l.last(), Some(&P::Present));
        assert_eq!(n(&l, &P::SimulateCars), 1, "1 step in normal play");
        assert_eq!(e.count, 1);
    }

    #[test]
    fn s7_f2_pause_does_not_simulate_nor_count() {
        let mut e = base();
        e.pause = true;
        let l = run(&mut e, &FrameInput::default());
        assert_eq!(n(&l, &P::SimulateCars), 0);
        assert_eq!(n(&l, &P::FrameCount), 0);
        assert_eq!(n(&l, &P::Draw), 1, "draws in pause");
        assert!(l.contains(&P::PlaySound), "the tail runs in pause");
        assert!(!l.contains(&P::ObjectLights));
    }

    #[test]
    fn s7_f2_esc_arms_and_after_pause() {
        let mut e = base();
        e.armed_esc = false;
        let mut i = FrameInput::default();
        run(&mut e, &i);
        assert!(e.armed_esc, "Esc released arms it");
        i.keys[key::ESC] = true;
        let l = run(&mut e, &i);
        assert!(e.pause);
        assert!(l.contains(&P::PauseSound(true)) && l.contains(&P::PauseCommentary(true)));
        let mut e = base();
        e.session_kind = 8;
        run(&mut e, &i);
        assert!(e.end && !e.pause);
        let mut e = base();
        e.sub_kind = 1;
        let l = run(&mut e, &i);
        assert!(l.contains(&P::ExitToFrontend) && !l.contains(&P::Teardown));
    }

    #[test]
    fn pause_opens_menu_in_mode_page() {
        for (mode, page) in [(0, 2), (2, 0), (1, 6), (5, 7)] {
            let mut e = base();
            e.session_kind = mode;
            e.menu.page = 0;
            e.menu.item = 3;
            let mut i = FrameInput::default();
            run(&mut e, &i);
            i.keys[key::ESC] = true;
            run(&mut e, &i);
            assert!(e.pause);
            assert_eq!((e.menu.page, e.menu.item), (page, 0), "mode {mode}");
        }
    }

    #[test]
    fn controller_commands_in_pause_menu() {
        use crate::controller::{ControllerReading, CIRCLE_BUTTON, CROSS_BUTTON};
        let read = |f: &dyn Fn(&mut ControllerReading)| {
            let mut l = ControllerReading::default();
            f(&mut l);
            let mut d = lm24_engine::input::Device::new();
            l.load_in_pause(&mut d);
            FrameInput::from_device(&d)
        };
        let loose = read(&|_| {});
        let mut e = base();
        let mut i = FrameInput::default();
        run(&mut e, &i);
        i.keys[key::ESC] = true;
        run(&mut e, &i);
        run(&mut e, &loose);
        assert!(e.pause);
        let audio = crate::pause_menu::items(e.menu.page)
            .iter()
            .position(|i| i.action == crate::pause_menu::Action::AudioOptions)
            .unwrap() as u32;
        for k in 0..audio {
            run(&mut e, &read(&|l| if k % 2 == 0 { l.cross[1] = true } else { l.left.1 = -1.0 }));
            run(&mut e, &loose);
        }
        assert_eq!(e.menu.item, audio);
        run(&mut e, &read(&|l| l.buttons[CROSS_BUTTON] = true));
        run(&mut e, &loose);
        assert_eq!(e.menu.page, crate::pause_menu::AUDIO_PAGE);
        run(&mut e, &read(&|l| l.buttons[CIRCLE_BUTTON] = true));
        run(&mut e, &loose);
        assert!(e.pause && e.menu.page != crate::pause_menu::AUDIO_PAGE);
        run(&mut e, &read(&|l| l.buttons[CIRCLE_BUTTON] = true));
        assert!(!e.pause, "on the main page, the circle goes back to the race");
    }

    #[test]
    fn end_practice_turns_on_end_with_abandonment() {
        let mut e = base();
        e.session_kind = 0;
        let mut i = FrameInput::default();
        run(&mut e, &i);
        i.keys[key::ESC] = true;
        run(&mut e, &i);
        assert!(e.pause && e.menu.page == 2);
        i.keys[key::ESC] = false;
        run(&mut e, &i);
        for _ in 0..3 {
            i.keys[key::LOW_ARROW] = true;
            run(&mut e, &i);
            i.keys[key::LOW_ARROW] = false;
            run(&mut e, &i);
        }
        assert_eq!(e.menu.item, 3, "END PRACTICE");
        i.keys[key::CONFIRM] = true;
        let l = run(&mut e, &i);
        assert!(!e.pause && e.end && e.arrival && e.abandoned && e.automatic_driver);
        assert!(l.contains(&P::PauseSound(false)) && l.contains(&P::PauseCommentary(false)));
        assert!(arrival_screen(&e).is_some());
        i.keys[key::CONFIRM] = false;
        run(&mut e, &i);
        i.keys[key::ESC] = true;
        run(&mut e, &i);
        assert!(e.counter_end > ARRIVAL_DARKENS_OF - 1, "{}", e.counter_end);
        i.keys[key::ESC] = false;
        for _ in 0..60 {
            run(&mut e, &i);
        }
        assert!(e.engine_screen || e.name_request, "at 300 it decides");
    }

    #[test]
    fn s7_f2_161_only_to_exit_from_intro() {
        let mut e = base();
        e.active_intro = true;
        e.intro_mode = 1;
        e.has_player = true;
        e.camera_kind_player = 2;
        let mut i = FrameInput::default();
        i.keys[key::ESC] = true;
        let l = run(&mut e, &i);
        assert!(!e.active_intro);
        assert_eq!(n(&l, &P::SimulateCars), 161 + 1);
        assert_eq!(e.c828, -161);
        assert!(l.contains(&P::PlayerCamera { tipo2: true }));
        let mut e = base();
        e.session_kind = 3;
        e.active_intro = true;
        e.intro_mode = 1;
        let l = run(&mut e, &i);
        assert_eq!(n(&l, &P::SimulateCars), 1);
    }

    #[test]
    fn s7_f2_intro_activates_flame_hooks_and_does_not_simulate() {
        let mut e = base();
        e.active_intro = true;
        e.intro_mode = 2;
        let l = run(&mut e, &FrameInput::default());
        assert_eq!(n(&l, &P::SimulateCars), 0);
        assert!(l.contains(&P::Function(0x40e430)));
    }

    #[test]
    fn camera_s7_f2_keys_and_limits() {
        let mut e = base();
        e.has_player = true;
        e.scancodes_camera = [10, 11, 12, 13];
        e.cam_a = 145;
        e.cam_b = 640;
        let mut i = FrameInput::default();
        i.keys[10] = true; // +a
        i.keys[13] = true; // -b
        run(&mut e, &i);
        assert_eq!(e.cam_a, 0x96, "limit 150");
        assert_eq!(e.cam_b, 0x276, "limit 630");
        assert_eq!((e.cam_pub_a, e.cam_pub_b), (0x96, 0x276));
        let mut e2 = base();
        e2.has_player = true;
        e2.camera_kind_player = 1;
        e2.scancodes_camera = [10, 11, 12, 13];
        e2.cam_a = 100;
        run(&mut e2, &i);
        assert_eq!(e2.cam_a, 100);
    }

    #[test]
    fn s7_f2_hour_and_haze() {
        let mut e = base();
        e.hour = 0;
        e.last_light = 0;
        e.fog = true;
        e.rgb_fog = [0x20, 0x10, 0x11];
        e.weather_interval = 100;
        let l = run(&mut e, &FrameInput::default());
        assert!(l.contains(&P::FogColor([0x10, 0, 1])));
        assert!(l.contains(&P::Function(0x48f5c0)), "hour - light > interval");
        assert_eq!(e.last_light, 0);
        assert!(l.contains(&P::Function(0x48f9c0)));
        let mut e = base();
        e.hour = 0;
        e.fog = true;
        e.weather_interval = i32::MAX;
        let l = run(&mut e, &FrameInput::default());
        assert_eq!(e.last_light, -DAY_SECONDS);
        assert!(!l.contains(&P::Function(0x48f5c0)));
    }

    #[test]
    fn s7_f2_listener_and_commentary() {
        let mut e = base();
        e.kind_current_camera = 3;
        let l = run(&mut e, &FrameInput::default());
        assert!(l.contains(&P::Listener(Listener::Camera)));
        let mut e = base();
        let l = run(&mut e, &FrameInput::default());
        assert!(l.contains(&P::Listener(Listener::Car)));
        let mut e = base();
        e.hour = 1000 + 0x5461;
        let l = run(&mut e, &FrameInput::default());
        assert_eq!(
            l.iter().filter(|p| matches!(p, P::Commentary(_))).count(),
            1
        );
        assert!(l.contains(&P::Commentary(12)));
        let l = run(&mut e, &FrameInput::default());
        assert!(
            !l.iter().any(|p| matches!(p, P::Commentary(_))),
            "only once"
        );
        let mut e = base();
        e.hour = 500;
        run(&mut e, &FrameInput::default());
        assert_eq!(e.elapsed, 500 - 1000 + DAY_SECONDS);
    }

    #[test]
    fn s7_f2_draw_only_if_consumes_in_event_1c20() {
        let mut e = base();
        e.hour = 0x1c20;
        let mut calls = 0;
        let l = frame(&mut e, &FrameInput::default(), &mut || {
            calls += 1;
            4
        });
        assert_eq!(calls, 1);
        assert!(l.contains(&P::Commentary(15)));
        let mut e = base();
        let mut calls = 0;
        frame(&mut e, &FrameInput::default(), &mut || {
            calls += 1;
            0
        });
        assert_eq!(calls, 0);
    }

    #[test]
    fn s7_f3_branch_4bc81c_has_no_tail_nor_sound() {
        let mut e = base();
        e.only_drawing = true;
        let l = run(&mut e, &FrameInput::default());
        assert_eq!(
            l,
            [
                P::Input,
                P::FixedCamera,
                P::PosStep,
                P::NewFrame,
                P::Clear,
                P::Function(0x459550),
                P::Function(0x40a780),
                P::Present,
                P::Function(0x451fe0),
            ]
        );
        assert_eq!(e.c828, 1);
    }

    #[test]
    fn s7_f4_tail_in_order() {
        let mut e = base();
        e.vsync = true;
        e.bars = true;
        e.active_avi = true;
        e.avi_by_dll = true;
        e.drawing_frames = 20;
        e.acum_x = 639;
        let mut i = FrameInput::default();
        i.delta_x = 50;
        i.delta_y = -50;
        let l = run(&mut e, &i);
        assert_eq!((e.acum_x, e.acum_y), (639, 0), "0..width-1, 0..height-1");
        let k = l.len();
        assert_eq!(
            l[k - 5..],
            [
                P::WaitFrameEnd,
                P::DiagnosticsBars,
                P::PlaySound,
                P::Present,
                P::CaptureAvi { by_dll: true },
            ]
        );
        e.drawing_frames = 21;
        e.without_present = true;
        let l = run(&mut e, &i);
        assert!(!l.iter().any(|p| matches!(p, P::CaptureAvi { .. })));
        assert!(!l.contains(&P::Present));
        e.avi_every = 0;
        run(&mut e, &i);
    }

    #[test]
    fn s7_f5_output_one_time_with_teardown() {
        let mut e = base();
        e.exit_requested = true;
        let l = run(&mut e, &FrameInput::default());
        assert_eq!(n(&l, &P::ExitToFrontend), 1);
        assert_eq!(n(&l, &P::Teardown), 1);
        assert!(e.state_to_zero);
        assert!(
            l.iter().position(|p| *p == P::ExitToFrontend)
                < l.iter().position(|p| *p == P::Teardown)
        );
        let mut e = base();
        e.door = false;
        e.exit_requested = true;
        let l = run(&mut e, &FrameInput::default());
        assert!(!e.state_to_zero && !l.contains(&P::ExitToFrontend));
        assert_eq!(n(&l, &P::Teardown), 1);
    }

    #[test]
    fn s7_f5_button_only_exits_in_kinds_7_and_8() {
        let mut i = FrameInput::default();
        i.buttons[0] = true;
        let mut e = base();
        assert!(
            !run(&mut e, &i).contains(&P::Teardown),
            "type 5: only the exit button"
        );
        for t in [7, 8] {
            let mut e = base();
            e.session_kind = t;
            assert!(run(&mut e, &i).contains(&P::Teardown), "type {t}");
        }
    }

    #[test]
    fn output_s7_f5_menu() {
        let mut e = base();
        e.exit_menu = true;
        e.menu_sel = 0;
        e.stopped = true;
        let mut i = FrameInput::default();
        i.keys[key::MENU_DIR] = true;
        run(&mut e, &i);
        assert_eq!(e.menu_sel, 1);
        i.keys[key::CONFIRM] = true;
        run(&mut e, &i);
        assert!(e.exit_requested && !e.exit_menu);
        assert!(e.order_6eacf8_to_minus_1, "0x451b63: 6eacf8 = -1");
    }

    #[test]
    fn engine_s7_f5_screens() {
        for t in 1..=5 {
            let mut e = base();
            e.engine_screen = true;
            e.session_kind = t;
            let l = run(&mut e, &FrameInput::default());
            assert_eq!(l.last(), Some(&P::Function(0x4521d0)));
            assert!(l.contains(&P::Function(0x405840)));
            assert!(!l.contains(&P::Draw));
        }
        for (from, to) in [(9, 3), (10, 4), (11, 5)] {
            let mut e = base();
            e.engine_screen = true;
            e.session_kind = from;
            let mut i = FrameInput::default();
            i.keys[100] = true;
            run(&mut e, &i);
            assert_eq!(e.session_kind, from, "any other key does not leave");
            i.keys[key::ESC] = true;
            let l = run(&mut e, &i);
            assert_eq!(e.session_kind, to);
            assert!(!e.engine_screen);
            assert!(l.contains(&P::Function(0x4668a0)));
        }
        let mut e = base();
        e.engine_screen = true;
        e.session_kind = 6;
        let l = run(&mut e, &FrameInput::default());
        assert!(l.contains(&P::Teardown) && e.state_to_zero);
    }

    #[test]
    fn grid_s7_f5_list_scrolls_alone_and_exits_in_end() {
        let mut e = base();
        e.engine_screen = true;
        e.session_kind = 11;
        e.n_cars = 3;
        let i = FrameInput::default();
        run(&mut e, &i);
        assert_eq!((e.drawn_scroll, e.scroll), (0, 2));
        for _ in 0..719 {
            run(&mut e, &i);
        }
        assert!(e.engine_screen && e.scroll == 1440);
        run(&mut e, &i);
        assert_eq!((e.engine_screen, e.session_kind), (false, 5));
        assert!(!e.return_request);
    }

    #[test]
    fn screens_9_11_s7_f5_scroll() {
        let mut e = base();
        e.engine_screen = true;
        e.session_kind = 9;
        e.n_cars = 3; // (3+1)>>1 * 400 = 800
        e.scroll = 795;
        e.flag_scroll = true;
        let mut i = FrameInput::default();
        i.keys[key::LOW_MENU] = true;
        run(&mut e, &i);
        assert_eq!(e.scroll, 800);
        run(&mut e, &i);
        assert_eq!(e.scroll, 800, "at the limit it does not go further");
        i.keys[key::LOW_MENU] = false;
        i.keys[key::MENU_TOP] = true;
        for _ in 0..200 {
            run(&mut e, &i);
        }
        assert_eq!(e.scroll, 320);
    }

    #[test]
    fn debug_s7_f6_camera() {
        let mut e = base();
        e.free_camera = true;
        e.n_cars = 4;
        e.camera_car = 0;
        let mut i = FrameInput::default();
        i.keys[key::CAM_ANT_CAR] = true;
        i.keys[key::TURBO_CAMERA] = true;
        i.keys[key::CAM_TO_MORE] = true;
        run(&mut e, &i);
        assert_eq!(e.camera_car, 3, "previous wraps around");
        assert_eq!(e.cam_pub_a, 20, "turbo = 20");
    }

    #[test]
    fn s7_f2_race_order_measure_with_demo_is_fog() {
        let mut e = base();
        e.demo = true;
        e.fog = true;
        let l = run(&mut e, &FrameInput::default());
        let pos = |p: P| l.iter().position(|x| *x == p).unwrap();
        let order = [
            pos(P::PrepareFrame),
            pos(P::Function(0x40b7f0)),
            pos(P::Function(0x4669e0)),
            pos(P::FogColor([-0x10; 3])),
            pos(P::SimulateCars),
            pos(P::PosStep),
            pos(P::Function(0x4842c0)),
            pos(P::Listener(Listener::Car)),
            pos(P::Function(0x429990)),
            pos(P::Function(0x47a3f0)),
            pos(P::NewFrame),
            pos(P::Draw),
        ];
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    }

    #[test]
    fn camera_s7_f2_keys_only_with_kind_player_zero() {
        let mut i = FrameInput::default();
        i.keys[10] = true;
        let mut e = base();
        e.scancodes_camera = [10, 11, 12, 13];
        e.cam_a = 100;
        run(&mut e, &i);
        assert_eq!(e.cam_a, 100, "without a player it does not move");
        e.has_player = true;
        run(&mut e, &i);
        assert_eq!(e.cam_a, 110);
        e.camera_kind_player = 1;
        run(&mut e, &i);
        assert_eq!(e.cam_a, 110, "only with the camera of type 0");
    }

    #[test]
    fn s7_f2_ignored_esc_with_output_menu_or_demo() {
        let mut i = FrameInput::default();
        i.keys[key::ESC] = true;
        let mut e = base();
        e.exit_menu = true;
        run(&mut e, &i);
        assert!(!e.pause);
        let mut e = base();
        e.demo = true;
        run(&mut e, &i);
        assert!(!e.pause, "the demo does not pause");
    }

    #[test]
    fn s7_f2_esc_with_end_anticipates_counter() {
        let mut i = FrameInput::default();
        i.keys[key::ESC] = true;
        let mut e = base();
        e.end = true;
        e.counter_end = 3;
        run(&mut e, &i);
        assert_eq!(e.counter_end, 0xfa);
        e.counter_end = 0x100;
        run(&mut e, &i);
        assert_eq!(e.counter_end, 0x100, "does not go back");
    }

    #[test]
    fn s7_f2_kind_8_long_finishes_and_hears_from_camera() {
        let mut e = base();
        e.session_kind = 8;
        e.drawing_frames = 18001;
        let l = run(&mut e, &FrameInput::default());
        assert!(e.end);
        assert!(l.contains(&P::Listener(Listener::Camera)));
    }

    fn in_arrival(kind: i32) -> FrameState {
        let mut e = base();
        e.session_kind = kind;
        e.end = true;
        e.arrival = true;
        e
    }

    #[test]
    fn arrival_lf07_line() {
        assert_eq!(arrival_line(1, false, 1), Some(0x6d));
        assert_eq!(arrival_line(2, false, 8), Some(0x74));
        assert_eq!(arrival_line(2, false, 9), None);
        assert_eq!(arrival_line(1, false, 0), None);
        assert_eq!(arrival_line(4, false, 3), Some(0xb7));
        assert_eq!(arrival_line(3, false, 4), None);
        assert_eq!(arrival_line(5, false, 1), Some(0xb1));
        assert_eq!(arrival_line(5, false, 3), Some(0xb0));
        assert_eq!(arrival_line(5, false, 0), Some(0xaf));
        assert_eq!(arrival_line(5, true, 1), None);
        assert_eq!(arrival_line(0, false, 1), None);
        assert_eq!(arrival_line(9, false, 1), None);
    }

    #[test]
    fn arrival_lf07_banner() {
        use crate::race_hud::HudFont;
        let b = |session, aband, pos, language, scale| {
            arrival_banner(session, aband, pos, language, scale, (320, 240), |t: &str| 10 * t.len() as i32, 0x20)
        };
        let q = b(9, false, 5, 1, 1.0);
        assert_eq!((q[0].text.as_str(), q[0].y, q[0].factor), ("FIN DES QUALIFICATIONS", 235, 4096));
        assert_eq!(b(11, true, 1, 0, 0.5)[0].factor, 2048);
        let w = b(1, false, 1, 5, 1.0);
        assert_eq!((w[0].text.as_str(), w[0].font, w[0].y), ("VENCEDOR", HudFont::Stopwatch, 0xaf));
        assert_eq!(b(2, true, 3, 0, 1.0)[0].text, "RETIRED");
        assert_eq!(b(1, true, 3, 4, 1.0)[0].text, "RITIRATO");
        assert!(b(0, true, 3, 0, 1.0).is_empty());
        let n = b(1, false, 22, 0, 1.0);
        assert_eq!(n[0], BannerText { text: "22".into(), font: HudFont::Arrows, x: 320, y: 0xb4, factor: 8192 });
        assert_eq!(n[1], BannerText { text: "ND".into(), font: HudFont::Stopwatch, x: 360, y: 0xaf + 16, factor: 8192 });
        for (p, suf) in [(2, "ND"), (3, "RD"), (4, "TH"), (11, "TH"), (13, "TH"), (21, "ST"), (23, "RD"), (31, "ST"), (41, "ST"), (44, "TH")] {
            assert_eq!(b(1, false, p, 0, 1.0)[1].text, suf);
        }
        assert_eq!(b(1, false, 21, 5, 1.0).len(), 1);
    }

    #[test]
    fn banner_lf07_alpha_is_from_darkening() {
        assert_eq!(arrival_banner_scale(0), 0.0);
        assert!((arrival_banner_scale(5) - 5.0 / 15.0).abs() < 1e-6);
        assert_eq!(arrival_banner_scale(15), 1.0);
        assert_eq!(arrival_banner_scale(200), 1.0);
        assert_eq!(arrival_darkening_alpha(250), 0);
        assert_eq!(arrival_darkening_alpha(251), 5);
        assert_eq!(arrival_darkening_alpha(275), 127);
        assert_eq!(arrival_darkening_alpha(299), 249);
        assert_eq!(arrival_darkening_alpha(300), 255);
        assert_eq!(arrival_darkening_alpha(301), 0);
    }

    #[test]
    fn lf07_counter_goes_up_1_per_frame_with_automatic_driver() {
        let mut e = in_arrival(0);
        for n in 1..=5 {
            run(&mut e, &FrameInput::default());
            assert_eq!(e.counter_end, n);
        }
        assert!(e.automatic_driver);
        assert_eq!(arrival_screen(&e).unwrap().banner_scale, 5.0 / 15.0);
        let mut o = base();
        o.end = true;
        run(&mut o, &FrameInput::default());
        assert_eq!(o.counter_end, 0);
        assert!(arrival_screen(&o).is_none() && !o.automatic_driver);
    }

    #[test]
    fn lf07_decision_in_t_300() {
        assert_eq!(arrival_decision(0, true, false), ArrivalDecision::NameInput);
        assert_eq!(
            arrival_decision(0, false, false),
            ArrivalDecision::ExitToFrontend
        );
        for t in [1, 2] {
            assert_eq!(arrival_decision(t, true, false), ArrivalDecision::Repeat);
            assert_eq!(arrival_decision(t, true, true), ArrivalDecision::ExitAlready);
        }
        assert_eq!(
            arrival_decision(10, true, false),
            ArrivalDecision::ExitToFrontend
        );
        let mut e = in_arrival(0);
        e.counter_end = 300;
        e.arrival_enters_in_top6 = true;
        let l = run(&mut e, &FrameInput::default());
        assert!(e.name_request && !e.engine_screen);
        assert!(l.contains(&P::PauseSound(true)) && l.contains(&P::Function(0x42d950)));
        let mut e = in_arrival(0);
        e.counter_end = 300;
        run(&mut e, &FrameInput::default());
        assert!(!e.name_request && e.engine_screen);
        let l = run(&mut e, &FrameInput::default());
        assert!(l.contains(&P::ExitToFrontend));
        let mut e = in_arrival(0);
        e.counter_end = 299;
        run(&mut e, &FrameInput::default());
        assert!(!e.engine_screen && !e.name_request);
    }
}
