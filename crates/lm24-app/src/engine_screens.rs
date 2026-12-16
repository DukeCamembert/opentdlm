//! Engine screens: the five gates of `RaceFrame`. Pure logic plus a trait of effects.
//!
//! | Gate | Address |
//! |---|---|
//! | drawing of screens 1-5 | `0x405840` |
//! | input/output of screens 1-5 | `0x4521d0` |
//! | list of screens 9/10/11 | `0x40c200` |
//! | end of the race | `0x47b430` |
//! | pit window | `0x40b7f0` |


/// Addresses through which `AppEffects::call_function` calls these gates.
pub mod address {
    pub const SCREEN_DRAWING_1_5: u32 = 0x405840;
    pub const SCREEN_INPUT_1_5: u32 = 0x4521d0;
    pub const LIST_9_10_11: u32 = 0x40c200;
    pub const RACE_END: u32 = 0x47b430;
    pub const LAP_END_TRANSITION: u32 = 0x40b7f0;
}

/// The effects that the five gates ask for.
pub trait ScreenEffects {
    /// `g_dwGfxSetZBufferMode(mode)`.
    fn zbuffer_mode(&mut self, mode: u32);
    /// `FUN_00403990(p1, p2)`: the menu HUD.
    fn menus_hud(&mut self, p1: i32, p2: i32);
    /// `g_dwSoundPause(pause)`.
    fn pause_sound(&mut self, pause: bool);
    /// `g_dwComPause(pause)`.
    fn pause_commentary(&mut self, pause: bool);
    /// `FUN_004668a0`: restart of the race.
    fn race_restart(&mut self);
    /// `FUN_0042d950`: starts the screen transition by race class.
    fn transition_per_class(&mut self);
    /// Panel of the list (`FUN_00406df0`, `FUN_0048f340`) with the index `DAT_006eac30 % 10`.
    fn list_panel(&mut self, mod_index_10: u32);
    /// `FUN_00403860`, `FUN_00403090`, `FUN_0040c7e0`, `FUN_0040be20`, in this order.
    fn list_parts(&mut self);
    /// `FUN_0040ac00`: the pit screen, drawn by `0x40b7f0`.
    fn lap_statistics(&mut self);
    /// `(_DAT_006c9fac, _DAT_006c9fa8)`: the width and height of the screen (floats).
    fn canvas(&self) -> [f32; 2];
    /// The loop of `FUN_004521d0` (`0x45241d..0x45247e`): `[0x6eacf4 + DAT_004a94f4[car+0x5b4] × 4]
    /// = car+0x538..`, the finishing order.
    fn arrival_order(&mut self);
}

/// Global state touched by the gates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, bevy::prelude::Resource)]
pub struct ScreenState {
    /// `DAT_006ee268`/`DAT_006ee269`: left and right of the previous frame.
    pub pulses_6ee268: [bool; 2],
    /// `DAT_009fe430`.
    pub counter_9fe430: u32,
    /// `DAT_004bc828`: frame counter.
    pub frame_4bc828: u32,
    /// `DAT_006ee264`: menu choice, modulo 4.
    pub choice_6ee264: u32,
    /// `DAT_006ee26c` (second argument of `0x405840`).
    pub arg_6ee26c: i32,
    /// `DAT_006ee0c8`: frames without a key.
    pub without_key_6ee0c8: u32,
    /// `DAT_006c9fd0`.
    pub c9fd0: u32,
    /// `DAT_006c15dc`: != 0 = branch of the menu screens.
    pub c15dc: u32,
    /// `DAT_004bc814`.
    pub f814: bool,
    /// `DAT_004bc815`.
    pub f815: bool,
    /// `DAT_004bc816`.
    pub f816: bool,
    /// `DAT_009fe42c`.
    pub end_9fe42c: bool,
    /// `DAT_004bcf4c`.
    pub state_4bcf4c: i32,
    /// `DAT_004bdb1c`.
    pub state_4bdb1c: i32,
    /// `DAT_004bd980`: the window of the pit animation.
    pub window_4bd980: i32,
    /// `DAT_004bc80c`: != 0 = transition active.
    pub transition_4bc80c: bool,
    /// `DAT_006ea98c`: type of the screen (1-5 race menu). Types 3/4/5 fix the index at 3.
    pub kind_6ea98c: u32,
    /// `*(DAT_004bd988 + 0x26e4)`: `== 2` chooses the value 614.0f in the transition.
    pub mode_26e4: i32,
    /// `DAT_006ee074` (float bits): `0x44000000` (512.0f) with `DAT_004bd980 >= 0`.
    pub color_6ee074: u32,
    /// Value (float bits) of the transition viewport: `0x44190000` (614.0f) or `0x44000000`.
    pub transition_color: u32,
    /// Phase of the transition rectangle in the last step.
    pub transition_phase: TransitionPhase,
    /// `(x, y, w, h)` of the last `SetViewport` of `0x40b7f0` (the game view in the pit window).
    pub viewport_transition: [i32; 4],
    /// `DAT_006c1a74` (`-31` in option 0).
    pub c1a74: i32,
    /// `DAT_006fd414` (`1` in option 2).
    pub fd414: u32,
    /// `DAT_004a9694` (`0` in option 2).
    pub a9694: u32,
    /// `_DAT_004a968c` (`0` in option 2).
    pub a968c: u32,
    /// `DAT_004a92a0` (`0` in options 0/1/2).
    pub a92a0: u32,
}

/// Phase of the transition rectangle, by `|DAT_004bd980|`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransitionPhase {
    /// Has not run yet.
    #[default]
    Nil,
    /// `|v| < 10`: fixed rectangle (x = clamp(6c9f8c - 320), y = clamp(6c9f90 - 183), 228 x 366).
    Fixed,
    /// `|v| >= 10`: interpolation with `t = (v - 10) / 50` ([`pit_window`]); `v - 10` is kept here.
    Interpolated { v_minus_10: i32 },
}

/// `0x44190000` = 614.0f.
pub const COLOR_614: u32 = 0x4419_0000;
/// `0x44000000` = 512.0f.
pub const COLOR_512: u32 = 0x4400_0000;

// ---------------------------------------------------------------- 0x405840
/// `FUN_00405840`: screens 1-5. `p1 = DAT_006ee264`, `p2 = DAT_006ee26c`.
pub fn draw_screen_1_5(e: &mut ScreenState, fx: &mut impl ScreenEffects) {
    fx.zbuffer_mode(0);
    e.counter_9fe430 = e.counter_9fe430.wrapping_add(1);
    fx.menus_hud(e.choice_6ee264 as i32, e.arg_6ee26c);
}

// 0x403990 (the list)
/// `DAT_0049a474`: the height of a line of the car list of `FUN_00403990`.
pub const LINE_HEIGHT: i32 = 0x22;
/// `0x110`: the height of the list window (the maximum offset is `n × 0x22 − 0x110`).
pub const LIST_WINDOW_HEIGHT: i32 = 0x110;
/// `DAT_0049a470`: the multiplier of the division by `0x22` (`MUL`, `SHR EDX, 4` = `>> 36`).
pub const M_49A470: u32 = 0x7878_7879;

/// A line of the car list of screens 1–5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListLine {
    /// The `k` of `DAT_004bda5c[k]`; the number written (`"%i"`, `DAT_0049a478`) is `k + 1`.
    pub k: usize,
    /// The car (the index in the car table, as in [`crate::race::Standings::table_4bd998`]).
    pub car: usize,
    /// The `y` of the line.
    pub y: i32,
    /// `DAT_004bd988 == car`: both boxes of the line are `0x2b` (else `0x29`).
    pub from_player: bool,
    /// `car+0x5b4` of the car: the `nn` of «LMCARnn», the record of the name table
    /// ([`crate::model_names`]).
    pub nn_5b4: usize,
}

/// What `FUN_00403990` computes about the list before drawing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen15List {
    /// The top of the clip (`FUN_0044ffb0(0, cy − 0x96, w, 273.0, 512.0)`).
    pub cut_top: i32,
    /// The visible lines, from top to bottom.
    pub lines: Vec<ListLine>,
    /// The upper arrow (`0 < DAT_004a94f0`).
    pub arrow_above: bool,
    /// The lower arrow (`DAT_004a94f0 < n × 0x22 − 0x110`).
    pub below_arrow: bool,
}

/// The car list of `FUN_00403990` (`0x403b49..0x403c48`, and the arrows at `0x40410f`/`0x404205`).
pub fn screen_1_5_list(
    displacement: &mut i32,
    p2: i32,
    n: i32,
    cy: i32,
    table: &[Option<usize>],
    player: usize,
) -> Screen15List {
    let mut d = if *displacement < p2 { 0 } else { displacement.wrapping_sub(p2) };
    let maximum = n.wrapping_mul(LINE_HEIGHT).wrapping_sub(LIST_WINDOW_HEIGHT);
    if maximum < d {
        d = maximum;
    }
    *displacement = d;
    let top = cy - 0x96;
    let (mut k, mut y) = if n.wrapping_mul(LINE_HEIGHT) < LIST_WINDOW_HEIGHT {
        (0, top)
    } else {
        let r = d.wrapping_rem(LINE_HEIGHT);
        let r = r + ((r >> 31) & LINE_HEIGHT);
        (lm24_engine::telemetry::divide(d, M_49A470, 36), top - r)
    };
    let background = cy + 0x7a;
    let mut lines = Vec::new();
    while y < background && k < n {
        if let Some(Some(car)) = usize::try_from(k).ok().and_then(|i| table.get(i)).copied() {
            lines.push(ListLine {
                k: k as usize,
                car,
                y,
                from_player: car == player,
                nn_5b4: 0,
            });
        }
        k += 1;
        y += LINE_HEIGHT;
    }
    Screen15List {
        cut_top: top,
        lines,
        arrow_above: 0 < d,
        below_arrow: d < maximum,
    }
}

// ---------------------------------------------------------------- 0x4521d0
/// Threshold of `DAT_006ee0c8` (`0x708` frames without a key): above it `DAT_006c9fd0 = 0`.
pub const LIMIT_WITHOUT_KEY: u32 = 0x708;

/// Up/down key (`DAT_006ee26a/26b`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKey {
    Top,
    Low,
}

/// Moves `DAT_006ee264` (`& 3`): left pulse `(i - 1) & 3`, right pulse `(i + 1) & 3`.
pub fn move_choice(choice: u32, key: MenuKey) -> u32 {
    match key {
        MenuKey::Low => match choice.wrapping_add(1) & 3 {
            0 => 1,
            n => n,
        },
        MenuKey::Top => match choice.wrapping_sub(1) & 3 {
            0 => 3,
            n => n,
        },
    }
}

/// `DAT_006ee26c`: `2` with `DAT_00708784` or `DAT_006ee0c4` (down); `-2` with `DAT_007087a4` (up).
pub fn arg_6ee26c(go_down: bool, go_up: bool) -> i32 {
    if go_down {
        2
    } else if go_up {
        -2
    } else {
        0
    }
}

impl ScreenState {
    /// The state of a new race: the choice starts at 3, *CONTINUE* (`0x45283f`).
    pub fn from_race() -> Self {
        ScreenState { choice_6ee264: 3, ..Default::default() }
    }

    /// The keys of `FUN_004521d0` (`0x452240..0x4523b0`, `0x4525b0..0x4525ed`): the edge of
    /// left/right moves the choice.
    pub fn keys_4521d0(
        &mut self,
        sides: [bool; 2],
        keyboard_key: bool,
    ) -> Option<MenuKey> {
        let before = std::mem::replace(&mut self.pulses_6ee268, sides);
        self.without_key_6ee0c8 = if keyboard_key { 0 } else { self.without_key_6ee0c8 + 1 };
        match [sides[0] && !before[0], sides[1] && !before[1]] {
            [true, false] => Some(MenuKey::Top),
            [false, true] => Some(MenuKey::Low),
            // Both in the same frame cancel out (the choice is always in 1..=3).
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- 0x472f80

/// `FUN_004521d0`: only runs in the menu branch (`DAT_006c15dc != 0`). Returns whether it ran.
// `confirmed` and the key come from the caller.
pub fn screen_input_1_5(
    e: &mut ScreenState,
    key: Option<MenuKey>,
    confirmed: bool,
    fx: &mut impl ScreenEffects,
) -> bool {
    if e.c15dc == 0 {
        return false;
    }
    if (3..=5).contains(&e.kind_6ea98c) {
        e.choice_6ee264 = 3;
    } else if let Some(t) = key {
        e.choice_6ee264 = move_choice(e.choice_6ee264, t);
    }
    if confirmed {
        match e.choice_6ee264 & 3 {
            0 => {
                e.f816 = true;
                e.f814 = true;
                e.f815 = false;
                e.end_9fe42c = false;
                e.c15dc = 0;
                e.state_4bcf4c = 3;
                e.c1a74 = -31;
                fx.pause_sound(false);
                fx.pause_commentary(false);
                e.a92a0 = 0;
            }
            1 => {
                e.f816 = true;
                e.f814 = false;
                e.f815 = true;
                e.end_9fe42c = false;
                e.c15dc = 0;
                e.state_4bdb1c = 3;
                fx.pause_sound(false);
                fx.pause_commentary(false);
                e.a92a0 = 0;
            }
            2 => {
                e.f816 = false;
                e.f814 = false;
                e.f815 = false;
                e.end_9fe42c = false;
                e.c15dc = 0;
                e.fd414 = 1;
                e.a9694 = 0;
                e.a968c = 0;
                fx.race_restart();
                fx.pause_sound(false);
                fx.pause_commentary(false);
                e.a92a0 = 0;
            }
            _ => {
                fx.arrival_order();
                e.c9fd0 = 0;
                e.f816 = false;
            }
        }
    }
    if e.without_key_6ee0c8 > LIMIT_WITHOUT_KEY {
        // The finishing order, `DAT_006c9fd0 = 0`, `DAT_004bc816 = 0`.
        fx.arrival_order();
        e.c9fd0 = 0;
        e.f816 = false;
    }
    true
}

// ---------------------------------------------------------------- 0x40c200
/// `FUN_0040c200`: screens 9/10/11. `index_6eac30` = `DAT_006eac30`.
pub fn draw_list(e: &mut ScreenState, index_6eac30: u32, fx: &mut impl ScreenEffects) {
    fx.zbuffer_mode(0);
    e.counter_9fe430 = e.counter_9fe430.wrapping_add(1);
    fx.list_panel(index_6eac30 % 10);
    fx.list_parts();
    e.frame_4bc828 = e.frame_4bc828.wrapping_add(1);
}

// ---------------------------------------------------------------- 0x47b430

/// `FUN_0047b430`: end of the race / exit to the menus.
pub fn race_end(e: &mut ScreenState, fx: &mut impl ScreenEffects) {
    e.state_4bcf4c = 5;
    e.state_4bdb1c = 5;
    // Argument 1 (SoundPause and ComPause).
    fx.pause_sound(true);
    fx.pause_commentary(true);
    e.end_9fe42c = true;
    e.f814 = false;
    e.f815 = false;
    e.f816 = false;
    fx.transition_per_class(); // FUN_0042d950
}

// ---------------------------------------------------------------- 0x40b7f0
/// Final value of `DAT_004bd980`: closes the transition.
pub const FINAL_WINDOW: i32 = -0x3c;
/// Frames of interpolation of the animation.
pub const INTERPOLATION_FRAMES: u32 = 10;

/// `FUN_00494d90`: `double` -> `int` dropping the decimals (towards zero).
fn truncate(x: f64) -> i32 {
    x.trunc() as i32
}

/// `FUN_00494cd0`: `double` -> `int` rounding down.
pub fn floor(x: f32) -> i32 {
    f64::from(x).floor() as i32
}

/// The rectangle `(x, y, w, h)` of the game view in the pit window (`FUN_0040b7f0`
/// `0x40b858..0x40bd3e`).
pub fn pit_window(v: i32, canvas: [f32; 2]) -> [i32; 4] {
    let (width, height) = (floor(canvas[0]), floor(canvas[1]));
    let (lw, lh) = (f64::from(canvas[0]), f64::from(canvas[1]));
    // `0x6c9f8c/90 = floor(floor(w)·0,5)`.
    let cx = floor(width as f32 * 0.5);
    let cy = floor(height as f32 * 0.5);
    let a = v.wrapping_abs();
    let (x, y, mut w, mut h);
    if a < INTERPOLATION_FRAMES as i32 {
        x = truncate(f64::from(cx - 320));
        y = truncate(f64::from(cy - 183));
        w = 228;
        h = 366;
    } else {
        let t = ((a - 10) as f64 / 50.0) as f32;
        let tf = f64::from(t);
        let u = f64::from((1.0 - tf) as f32);
        let k = 0.25 - (tf - 0.5) * (tf - 0.5);
        let k32 = f64::from(k as f32);
        x = truncate(f64::from(cx - 320) * u + k * lw * 0.5);
        y = truncate(f64::from(cy - 183) * u + lh * k32 * 0.5);
        let c = |f: f32| f64::from(f);
        w = truncate(lw * c(0.643) * tf + c(228.48) + (lw - 640.0) * c(0.357) * tf);
        h = truncate(lh * c(0.237) * tf + c(366.24) + (lh - 480.0) * c(0.763) * tf);
    }
    if width < x + w {
        w = width - x;
    }
    if height < y + h {
        h = height - y;
    }
    [x, y, w, h]
}

/// `FUN_0040b7f0`: only with `DAT_004bc80c != 0`. `DAT_004bd980` goes down by 1 per call (if != 0).
pub fn lap_end_transition(
    e: &mut ScreenState,
    _step: i32,
    fx: &mut impl ScreenEffects,
) -> bool {
    if !e.transition_4bc80c {
        return false;
    }
    fx.lap_statistics();
    if e.window_4bd980 != 0 {
        e.window_4bd980 -= 1;
    }
    let v = e.window_4bd980.abs();
    e.viewport_transition = pit_window(e.window_4bd980, fx.canvas());
    e.transition_phase = if v < INTERPOLATION_FRAMES as i32 {
        TransitionPhase::Fixed
    } else {
        TransitionPhase::Interpolated {
            v_minus_10: v - INTERPOLATION_FRAMES as i32,
        }
    };
    e.transition_color = if e.window_4bd980 < 0 && e.mode_26e4 == 2 {
        COLOR_614
    } else {
        COLOR_512
    };
    if e.window_4bd980 >= 0 {
        e.color_6ee074 = COLOR_512;
    }
    if e.window_4bd980 == FINAL_WINDOW {
        // `0x40bd43..0x40be0f`: the full screen, with the same rule.
        e.transition_4bc80c = false;
        let t = fx.canvas();
        e.viewport_transition = [0, 0, floor(t[0]), floor(t[1])];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_1_5_car_list() {
        let table: Vec<Option<usize>> = (0..0x30).map(|i| (i < 24).then_some(i)).collect();
        let mut d = 0;
        let l = screen_1_5_list(&mut d, 0, 24, 240, &table, 5);
        assert_eq!(l.cut_top, 90);
        assert_eq!(l.lines.len(), 8, "272 / 34 whole lines");
        assert_eq!((l.lines[0].y, l.lines[7].y), (90, 90 + 7 * 34));
        assert!(l.lines[5].from_player && !l.lines[4].from_player);
        assert_eq!((l.arrow_above, l.below_arrow), (false, true));
        for _ in 0..17 {
            screen_1_5_list(&mut d, -2, 24, 240, &table, 5);
        }
        assert_eq!(d, 34);
        let l = screen_1_5_list(&mut d, 0, 24, 240, &table, 5);
        assert_eq!((l.lines[0].k, l.lines[0].y), (1, 90));
        let l = screen_1_5_list(&mut d, -2, 24, 240, &table, 5);
        assert_eq!((l.lines.len(), l.lines[0].y), (9, 88));
        assert!(l.arrow_above);
        d = 10_000;
        let l = screen_1_5_list(&mut d, 0, 24, 240, &table, 5);
        assert_eq!((d, l.lines[0].k, l.below_arrow), (544, 16, false));
        d = 1;
        screen_1_5_list(&mut d, 2, 24, 240, &table, 5);
        assert_eq!(d, 0);
        d = 0;
        let l = screen_1_5_list(&mut d, 0, 3, 240, &table, 5);
        assert_eq!(d, 3 * 34 - 272);
        assert_eq!(l.lines.iter().map(|x| x.y).collect::<Vec<_>>(), vec![90, 124, 158]);
        assert_eq!((l.arrow_above, l.below_arrow), (false, false));
        let mut t = table.clone();
        t[1] = None;
        let l = screen_1_5_list(&mut d, 0, 3, 240, &t, 5);
        assert_eq!(
            l.lines.iter().map(|x| (x.k, x.y)).collect::<Vec<_>>(),
            vec![(0, 90), (2, 158)]
        );
    }

    #[derive(Default)]
    struct Record(Vec<String>);
    impl ScreenEffects for Record {
        fn zbuffer_mode(&mut self, m: u32) {
            self.0.push(format!("z{m}"));
        }
        fn menus_hud(&mut self, a: i32, b: i32) {
            self.0.push(format!("hud{a},{b}"));
        }
        fn pause_sound(&mut self, p: bool) {
            self.0.push(format!("sound{p}"));
        }
        fn pause_commentary(&mut self, p: bool) {
            self.0.push(format!("com{p}"));
        }
        fn race_restart(&mut self) {
            self.0.push("restart".into());
        }
        fn transition_per_class(&mut self) {
            self.0.push("class".into());
        }
        fn list_panel(&mut self, i: u32) {
            self.0.push(format!("panel{i}"));
        }
        fn list_parts(&mut self) {
            self.0.push("parts".into());
        }
        fn arrival_order(&mut self) {
            self.0.push("order".into());
        }
        fn canvas(&self) -> [f32; 2] {
            [640.0, 480.0]
        }
        fn lap_statistics(&mut self) {
            self.0.push("stats".into());
        }
    }

    #[test]
    fn drawing_1_5_puts_zbuffer_0_count_and_flame_hud() {
        let mut e = ScreenState {
            choice_6ee264: 2,
            arg_6ee26c: 7,
            ..Default::default()
        };
        let mut fx = Record::default();
        draw_screen_1_5(&mut e, &mut fx);
        assert_eq!(fx.0, ["z0", "hud2,7"]);
        assert_eq!(e.counter_9fe430, 1);
    }

    #[test]
    fn choice_moves_module_4() {
        assert_eq!(move_choice(3, MenuKey::Low), 1); // (3+1)&3 = 0 -> 1
        assert_eq!(move_choice(1, MenuKey::Top), 3); // (1-1)&3 = 0 -> 3
        assert_eq!(move_choice(1, MenuKey::Low), 2);
        assert_eq!(move_choice(2, MenuKey::Top), 1);
    }

    #[test]
    fn input_only_runs_in_menu_branch() {
        let mut e = ScreenState::default();
        let mut fx = Record::default();
        assert!(!screen_input_1_5(
            &mut e,
            Some(MenuKey::Low),
            false,
            &mut fx
        ));
        assert_eq!(e.choice_6ee264, 0);
        e.c15dc = 1;
        assert!(screen_input_1_5(
            &mut e,
            Some(MenuKey::Low),
            false,
            &mut fx
        ));
        assert_eq!(e.choice_6ee264, 1);
    }

    #[test]
    fn option_2_restarts_and_takes_pause() {
        let mut e = ScreenState {
            c15dc: 1,
            choice_6ee264: 2,
            ..Default::default()
        };
        let mut fx = Record::default();
        screen_input_1_5(&mut e, None, true, &mut fx);
        assert_eq!(fx.0, ["restart", "soundfalse", "comfalse"]);
        assert_eq!((e.fd414, e.c15dc), (1, 0));
    }

    #[test]
    fn confirm_branches_0_1_3_and_kind_fixes_index() {
        let mut fx = Record::default();
        let mut e = ScreenState {
            c15dc: 1,
            choice_6ee264: 0,
            ..Default::default()
        };
        screen_input_1_5(&mut e, None, true, &mut fx);
        assert!(e.f816 && e.f814 && !e.f815);
        assert_eq!((e.state_4bcf4c, e.c1a74, e.c15dc), (3, -31, 0));
        let mut e = ScreenState {
            c15dc: 1,
            choice_6ee264: 1,
            ..Default::default()
        };
        screen_input_1_5(&mut e, None, true, &mut fx);
        assert!(e.f816 && !e.f814 && e.f815);
        assert_eq!(e.state_4bdb1c, 3);
        let mut e = ScreenState {
            c15dc: 1,
            choice_6ee264: 3,
            f816: true,
            c9fd0: 1,
            ..Default::default()
        };
        fx.0.clear();
        screen_input_1_5(&mut e, None, true, &mut fx);
        assert!(!e.f816);
        assert_eq!(e.c9fd0, 0);
        assert_eq!(fx.0, vec!["order".to_string()], "option 3 writes the finishing order");
        let mut e = ScreenState {
            c15dc: 1,
            kind_6ea98c: 4,
            choice_6ee264: 1,
            ..Default::default()
        };
        screen_input_1_5(&mut e, Some(MenuKey::Low), false, &mut fx);
        assert_eq!(e.choice_6ee264, 3);
    }

    #[test]
    fn more_0x708_frames_without_key_force_c9fd0_0() {
        let mut e = ScreenState {
            c15dc: 1,
            c9fd0: 1,
            without_key_6ee0c8: 0x708,
            ..Default::default()
        };
        let mut fx = Record::default();
        screen_input_1_5(&mut e, None, false, &mut fx);
        assert_eq!(e.c9fd0, 1);
        e.without_key_6ee0c8 = 0x709;
        screen_input_1_5(&mut e, None, false, &mut fx);
        assert_eq!(e.c9fd0, 0);
    }

    #[test]
    fn list_draws_with_index_mod_10_and_count_frame() {
        let mut e = ScreenState::default();
        let mut fx = Record::default();
        draw_list(&mut e, 23, &mut fx);
        assert_eq!(fx.0, ["z0", "panel3", "parts"]);
        assert_eq!((e.counter_9fe430, e.frame_4bc828), (1, 1));
    }

    #[test]
    fn transition_closes_in_minus_0x3c() {
        let mut e = ScreenState {
            transition_4bc80c: true,
            window_4bd980: -0x3a,
            ..Default::default()
        };
        let mut fx = Record::default();
        assert!(lap_end_transition(&mut e, 1, &mut fx));
        assert!(e.transition_4bc80c);
        assert!(lap_end_transition(&mut e, 1, &mut fx));
        assert_eq!(e.window_4bd980, FINAL_WINDOW);
        assert!(!e.transition_4bc80c);
        assert!(!lap_end_transition(&mut e, 1, &mut fx));
    }

    #[test]
    fn phase_transition_and_color() {
        let mut fx = Record::default();
        let mut e = ScreenState {
            transition_4bc80c: true,
            window_4bd980: -11,
            mode_26e4: 2,
            ..Default::default()
        };
        lap_end_transition(&mut e, 99, &mut fx);
        assert_eq!(e.window_4bd980, -12);
        assert_eq!(
            e.transition_phase,
            TransitionPhase::Interpolated { v_minus_10: 2 }
        );
        assert_eq!(e.transition_color, COLOR_614);
        e.window_4bd980 = -8;
        lap_end_transition(&mut e, 1, &mut fx);
        assert_eq!(e.transition_phase, TransitionPhase::Fixed);
        e.mode_26e4 = 0;
        lap_end_transition(&mut e, 1, &mut fx);
        assert_eq!(e.transition_color, COLOR_512);
        e.window_4bd980 = 5;
        lap_end_transition(&mut e, 1, &mut fx);
        assert_eq!((e.window_4bd980, e.color_6ee074), (4, COLOR_512));
        e.window_4bd980 = 0;
        lap_end_transition(&mut e, 1, &mut fx);
        assert_eq!(e.window_4bd980, 0);
    }

    #[test]
    fn pit_window_shrinks_to_228_per_366_and_lap() {
        let cases = [
            (59, [6, 5, 631, 475], [9, 8, 788, 592]),
            (35, [80, 88, 434, 392], [140, 133, 514, 467]),
            (10, [0, 57, 228, 366], [80, 117, 228, 366]),
            (0, [0, 57, 228, 366], [80, 117, 228, 366]),
            (-10, [0, 57, 228, 366], [80, 117, 228, 366]),
            (-11, [6, 60, 236, 368], [86, 120, 239, 370]),
            (-35, [80, 88, 434, 392], [140, 133, 514, 467]),
            (-60, [0, 0, 640, 479], [0, 0, 800, 599]),
        ];
        for (v, a640, a800) in cases {
            assert_eq!(pit_window(v, [640.0, 480.0]), a640, "v = {v}");
            assert_eq!(pit_window(v, [800.0, 600.0]), a800, "v = {v} a 800");
        }
    }

    #[test]
    fn transition_guard_viewport_is_lap_to_whole_screen_in_minus_0x3c() {
        let mut fx = Record::default();
        let mut e = ScreenState {
            transition_4bc80c: true,
            window_4bd980: 0x3c,
            ..Default::default()
        };
        lap_end_transition(&mut e, 1, &mut fx);
        assert_eq!(e.viewport_transition, [6, 5, 631, 475]);
        e.window_4bd980 = -0x3b;
        lap_end_transition(&mut e, 1, &mut fx);
        assert_eq!(e.viewport_transition, [0, 0, 640, 480]);
        assert!(!e.transition_4bc80c);
    }
}
