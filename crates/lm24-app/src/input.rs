//! The input: the GAME keys reach the car.
//!
//! The original has its own key map, copied here (`keydll::KEYBOARD_DEFAULTS`): `A` accelerates
//! (`0x1E`), `Z` brakes (`0x2C`), `←`/`→` steer (`0xCB`/`0xCD`), and so on, 15 actions in all. The
//! menu (screen 5) can change them. This module turns Bevy's keyboard into the engine's `Device`,
//! by DirectInput scancode.
//!
//! `LM24_INPUT=<seconds>` runs a plan of keys without a window and checks that the car reacts.

use bevy::prelude::Resource;
use bevy::prelude::{ButtonInput, KeyCode};
use lm24_core::fixed_timestep::{SIM_HZ, SIM_STEP};
use lm24_data::ai_sense::ANGLE_FULL;
use lm24_data::keydll::{ACTION_NAMES, KEYBOARD_DEFAULTS};
use lm24_engine::input::{Device, InputState, Binding, Mapping};
use lm24_engine::world::World;

use crate::simulation::RaceState;

// 1. The key map.

/// The variable of the debug camera mode. Without it, the camera is that of the car.
pub const VAR_FREE_CAMERA: &str = "LM24_CAM_FREE";

/// A key of the game's map: the DirectInput scancode (what `keydll.dll` reads), the action name and
/// Bevy's key.
#[derive(Debug, Clone, Copy)]
pub struct GameKey {
    /// The DirectInput scancode (`DIK_*`), the key of the DLL's buffer.
    pub scancode: u8,
    /// The action name, from `frontend.dll` (`accn`, `brake`, …).
    pub action: &'static str,
    /// The name shown in a log line (`A`, `←`, `PgUp`, …).
    pub name: &'static str,
}

/// The 15 keys of the game, in the order of the record (`+0xb8..+0xc6`): the exact copy of
/// [`KEYBOARD_DEFAULTS`].
pub const GAME_KEYS: [GameKey; 15] = [
    GameKey {
        scancode: 0x1e,
        action: "accn",
        name: "A",
    },
    GameKey {
        scancode: 0x2c,
        action: "brake",
        name: "Z",
    },
    GameKey {
        scancode: 0xcb,
        action: "left",
        name: "left arrow",
    },
    GameKey {
        scancode: 0xcd,
        action: "right",
        name: "right arrow",
    },
    GameKey {
        scancode: 0x1f,
        action: "upgear",
        name: "S",
    },
    GameKey {
        scancode: 0x2d,
        action: "downgear",
        name: "X",
    },
    GameKey {
        scancode: 0xc8,
        action: "lights",
        name: "up arrow",
    },
    GameKey {
        scancode: 0xd0,
        action: "back",
        name: "down arrow",
    },
    GameKey {
        scancode: 0xd2,
        action: "view",
        name: "Insert",
    },
    GameKey {
        scancode: 0xc9,
        action: "revup",
        name: "PgUp",
    },
    // `0xD1` is `DIK_NEXT` = PgDn.
    GameKey {
        scancode: 0xd1,
        action: "revdown",
        name: "PgDn",
    },
    GameKey {
        scancode: 0x18,
        action: "cam up",
        name: "O",
    },
    GameKey {
        scancode: 0x26,
        action: "cam down",
        name: "L",
    },
    GameKey {
        scancode: 0x17,
        action: "cam ?",
        name: "I",
    },
    GameKey {
        scancode: 0x25,
        action: "cam ?",
        name: "K",
    },
];

/// The key map of the race: the controls of the menu options, stored when the race starts.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct RaceMap(pub Mapping);

impl Default for RaceMap {
    fn default() -> Self {
        RaceMap(Mapping::keyboard())
    }
}

/// The engine's `Device` from Bevy's keyboard and a map: presses the scancode of each held key.
pub fn map_device(keys: &ButtonInput<KeyCode>, map: &Mapping) -> Device {
    let mut d = Device::new();
    for t in keys.get_pressed() {
        let Some(sc) = crate::menus::key_scancode(*t) else {
            continue;
        };
        if map.bindings.contains(&Binding::Key(sc)) {
            d.load_key(sc);
        }
    }
    d
}

/// Gives the map to the engine: the keyboard is the controller in use and also record 0.
pub fn apply_map(input: &mut InputState, map: &Mapping) {
    if input.slot != *map {
        input.slot = map.clone();
    }
    if input.record0 != *map {
        input.record0 = map.clone();
    }
}

/// The scancode of an action by name (`"accn"`, `"left"`, …). `None` if the name is not one of the
/// 15.
pub fn action_scancode(action: &str) -> Option<u8> {
    ACTION_NAMES
        .iter()
        .position(|n| *n == action)
        .map(|i| KEYBOARD_DEFAULTS[i])
}

/// The readable name of a game scancode (`A`, `←`, `Insert`, …); `"?"` if it is not one of the 15.
pub fn key_name(scancode: u8) -> &'static str {
    GAME_KEYS
        .iter()
        .find(|t| t.scancode == scancode)
        .map(|t| t.name)
        .unwrap_or("?")
}

/// The camera mode: `true` = free (debug), `false` = that of the car (the game).
pub fn free_camera(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1"))
}

/// The warning about `Bin\lemans.ini`: the game's file may have other keys than the defaults.
pub fn ini_notice(root: &std::path::Path) -> Option<String> {
    let path = lm24_core::game_dir::bin_dir(root).join("lemans.ini");
    let bytes = std::fs::read(&path).ok()?;
    let ini = lm24_data::lemans_ini::LemansIni::parse(&bytes).ok()?;
    // The keyboard is controller 0 (the keys at `+0x98` = block 0 `+0x14`).
    let keys = ini.command(0)?.keys;
    if keys == KEYBOARD_DEFAULTS {
        return None;
    }
    Some(format!(
        "warning: {} has keys other than the defaults ({:02X?}); the app uses the default map ({:02X?})",
        path.display(),
        keys,
        KEYBOARD_DEFAULTS
    ))
}

// 2. The run without a window.

/// What is expected from a phase of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Criterion {
    /// The car moved (the distance went up).
    Accelerated,
    /// The heading changed (the steering turned the car).
    Turned,
    /// The gear applied (`car.gear`) is this one at the end of the phase.
    Gear(i32),
    /// The speed went down (the brake).
    Braked,
}

/// A phase of the plan: a set of actions held during `[from, until)` seconds.
#[derive(Debug, Clone, Copy)]
pub struct InputPhase {
    /// The name shown in the report.
    pub name: &'static str,
    /// The start (seconds of simulated time).
    pub from: f32,
    /// The end (seconds of simulated time).
    pub until: f32,
    /// The actions held (the names of `ACTION_NAMES`).
    pub actions: &'static [&'static str],
    /// The acceptance criterion.
    pub criterion: Criterion,
}

/// The default plan: accelerate → steer → change gear → brake.
pub const INPUT_PLAN: [InputPhase; 6] = [
    InputPhase {
        name: "accelerate",
        from: 0.0,
        until: 2.0,
        actions: &["accn"],
        criterion: Criterion::Accelerated,
    },
    InputPhase {
        name: "left",
        from: 2.0,
        until: 3.0,
        actions: &["accn", "left"],
        criterion: Criterion::Turned,
    },
    InputPhase {
        name: "right",
        from: 3.0,
        until: 4.0,
        actions: &["accn", "right"],
        criterion: Criterion::Turned,
    },
    InputPhase {
        name: "shift up",
        from: 4.0,
        until: 5.0,
        actions: &["accn", "upgear"],
        criterion: Criterion::Gear(2),
    },
    InputPhase {
        name: "shift down",
        from: 5.0,
        until: 6.0,
        actions: &["accn", "downgear"],
        criterion: Criterion::Gear(1),
    },
    InputPhase {
        name: "brake",
        from: 6.0,
        until: 7.0,
        actions: &["brake"],
        criterion: Criterion::Braked,
    },
];

/// The end of the plan (seconds). Tested against the last phase of [`INPUT_PLAN`].
pub const PLANE_END: f32 = 7.0;

/// The `Device` of a phase: presses the keys of its actions.
fn action_device(actions: &[&str]) -> Device {
    let mut d = Device::new();
    for action in actions {
        if let Some(sc) = action_scancode(action) {
            d.load_key(sc);
        }
    }
    d
}

/// The keys of a phase, for the log (`A+left arrow`).
fn action_text(actions: &[&str]) -> String {
    actions
        .iter()
        .map(|a| match action_scancode(a) {
            Some(sc) => key_name(sc),
            None => "?",
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// The car heading in the engine's `COS` (`0..4095`, `ANGLE_FULL` = 360°), from the nose of the
/// orientation matrix.
pub fn car_heading(car: &lm24_data::car_sim::CarState) -> i32 {
    let n = lm24_engine::ai::nose(&car.orient);
    lm24_engine::ai::heading(n[0], n[2])
}

/// The heading difference `to − from` in `[-2048, 2048)` (half a turn to each side).
pub fn heading_difference(from: i32, to: i32) -> i32 {
    let mut d = (to - from).rem_euclid(ANGLE_FULL);
    if d >= ANGLE_FULL / 2 {
        d -= ANGLE_FULL;
    }
    d
}

/// Converts the engine heading to degrees (`ANGLE_FULL` = 360°).
pub fn heading_in_degrees(heading: i32) -> f32 {
    heading as f32 * 360.0 / ANGLE_FULL as f32
}

/// What a phase left for the report.
struct PhaseReport {
    name: &'static str,
    keys: String,
    distance: f32,
    heading: i32,
    speed: i32,
    gear: i32,
    ok: bool,
    note: String,
}

/// `LM24_INPUT=<seconds>`: the key reaches the car, without a window. Runs the real session with
/// the plan and prints a report.
pub fn run_headless(seconds: f32) -> i32 {
    let root = lm24_core::game_dir::root();
    if !lm24_core::game_dir::exists(&root) {
        println!("[skip] no game installation in {}", root.display());
        return 0;
    }
    let number: Option<u32> = std::env::var("LM24_TRACK")
        .ok()
        .and_then(|v| v.trim().parse().ok());
    let car_name = std::env::var("LM24_CAR").unwrap_or_else(|_| "LMCAR02".to_string());
    let world =
        match number.or_else(|| lm24_core::game_dir::tracks(&root).first().map(|t| t.number)) {
            Some(n) => match World::from_install(&root, n) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("[error] could not build the world of track {n}: {e}");
                    return 1;
                }
            },
            None => {
                println!("[skip] no track installed");
                return 0;
            }
        };

    let mut state = RaceState::from_world(&world, &root, &car_name);

    println!("== LM24_INPUT — the key reaches the car (no window) ==");
    println!("installation: {}", root.display());
    println!("track: {} ({:?})", world.track.name, world.track.dims);
    println!("car: {car_name}");
    if let Some(notice) = ini_notice(&root) {
        println!("{notice}");
    }
    println!(
        "game map (keydll::KEYBOARD_DEFAULTS + Bin\\lemans.ini +0x98): the 15 keys of the original"
    );
    for (i, t) in GAME_KEYS.iter().enumerate() {
        println!(
            "  {:<2} action {:<10} key {:<10} scancode {:#04x}",
            i + 1,
            t.action,
            t.name,
            t.scancode
        );
    }
    println!();
    println!("plan (seconds of simulated time, 30 Hz):");
    for f in INPUT_PLAN.iter() {
        println!(
            "  {:>4.1}-{:>4.1} s  {:<18} keys {:<18} criterion {:?}",
            f.from,
            f.until,
            f.name,
            action_text(f.actions),
            f.criterion
        );
    }
    println!();
    println!(
        "  step    t(s) | keys               | dir (steer)   | accn  | brake | gear (car) | v u/s | pos (x, z)         | heading   | wheels"
    );

    let mut reports: Vec<PhaseReport> = Vec::new();
    for phase in INPUT_PLAN.iter() {
        let n = (((phase.until - phase.from).max(0.0)) * SIM_HZ as f32).round() as u64;
        let d0 = state.walked_distance();
        let heading0 = car_heading(&state.car);
        let v0 = state.car.speed_mag;
        let txt_keys = action_text(phase.actions);
        for _ in 0..n {
            state.input.device = action_device(phase.actions);
            state.one_step();
            print_step(&state, &txt_keys);
        }
        let d1 = state.walked_distance();
        let heading1 = car_heading(&state.car);
        let v1 = state.car.speed_mag;
        let d_heading = heading_difference(heading0, heading1);
        let (ok, note) = match phase.criterion {
            Criterion::Accelerated => {
                let moved = d1 - d0;
                (moved > 0.1, format!("moved {moved:.3} E"))
            }
            Criterion::Turned => {
                let degrees = heading_in_degrees(d_heading);
                (
                    d_heading.abs() >= ANGLE_FULL / 360,
                    format!("heading {degrees:+.1}°"),
                )
            }
            Criterion::Gear(expected) => (
                state.car.gear == expected,
                format!("gear {} (expected {expected})", state.car.gear),
            ),
            Criterion::Braked => (v1 < v0, format!("speed {v0} -> {v1} u/step")),
        };
        reports.push(PhaseReport {
            name: phase.name,
            keys: txt_keys,
            distance: d1 - d0,
            heading: d_heading,
            speed: v1,
            gear: state.car.gear,
            ok,
            note,
        });
        println!(
            "  --- end of \"{}\" ({}) ---",
            phase.name,
            if ok { "OK" } else { "FALHOU" }
        );
    }

    // The tail: more time than the plan, without keys (the car rolls free).
    let total_target = (seconds.max(PLANE_END) * SIM_HZ as f32).round() as u64;
    let done = state.steps;
    if total_target > done {
        println!(
            "  --- tail: {} step(s) without keys ---",
            total_target - done
        );
        for _ in done..total_target {
            state.input.device = Device::new();
            state.one_step();
            print_step(&state, "(none)");
        }
    }

    println!();
    println!("== RESULT (the key -> the axis -> the movement) ==");
    let mut all_ok = true;
    for r in &reports {
        all_ok &= r.ok;
        println!(
            "  {:<18} keys {:<18} | {:<28} | dist {:.3} E | heading {:+.1}° | v {} | gear {} | {}",
            r.name,
            r.keys,
            r.note,
            r.distance,
            heading_in_degrees(r.heading),
            r.speed,
            r.gear,
            if r.ok { "OK" } else { "FALHOU" }
        );
    }
    // The steering: left and right must turn to opposite sides.
    let esq = reports
        .iter()
        .find(|r| r.name == "left")
        .map(|r| r.heading);
    let dir = reports
        .iter()
        .find(|r| r.name == "right")
        .map(|r| r.heading);
    if let (Some(esq), Some(dir)) = (esq, dir) {
        let opposite = esq.signum() * dir.signum() < 0;
        println!(
            "  steering: left {:+.1}° / right {:+.1}° -> {}",
            heading_in_degrees(esq),
            heading_in_degrees(dir),
            if opposite {
                "opposite sides OK"
            } else {
                "FAILED (same side)"
            }
        );
        all_ok &= opposite;
    }
    println!("  steps: {}", state.steps);
    println!("  result: {}", if all_ok { "OK" } else { "FALHOU" });
    if all_ok {
        0
    } else {
        1
    }
}

/// A log line per step: the state of the input and of the car.
fn print_step(state: &RaceState, keys: &str) {
    let e = state.input.read();
    let p = state.world_position();
    let wheels = state.pose.as_ref().map(|p| p.wheels_in_ground).unwrap_or(0);
    println!(
        "  {:>5} {:>6.2} | {:<18} | {:+5} ({:+4}) | {:#05x} | {:#05x} | {} ({}) | {:>5} | \
         ({:>7.2}, {:>7.2}) | {:>6.1}° | {}/4",
        state.steps,
        state.steps as f32 * SIM_STEP,
        keys,
        e.direction,
        state.car.steer,
        e.throttle,
        e.brake,
        e.gear,
        state.car.gear,
        state.car.speed_mag,
        p[0],
        p[2],
        heading_in_degrees(car_heading(&state.car)),
        wheels
    );
}

// 3. The tests.

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::car_sim::CarConfig;
    use lm24_data::cos::{self, CosFile, ENTRIES};
    use lm24_engine::car::PoseParameters;

    const PHYSICAL_KEYS: [KeyCode; 15] = [
        KeyCode::KeyA,
        KeyCode::KeyZ,
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::KeyS,
        KeyCode::KeyX,
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::Insert,
        KeyCode::PageUp,
        KeyCode::PageDown,
        KeyCode::KeyO,
        KeyCode::KeyL,
        KeyCode::KeyI,
        KeyCode::KeyK,
    ];

    fn trig() -> CosFile {
        CosFile {
            sin: (0..ENTRIES).map(cos::sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos::cos_of_sin_exact).collect(),
        }
    }

    fn synthetic_state() -> RaceState {
        RaceState::from_pieces(
            Vec::new(),
            Vec::new(),
            PoseParameters::default(),
            CarConfig::default(),
            trig(),
            [0.0, 0.0, 0.0],
            [0.0, 1.0],
        )
    }

    fn hurry_keys(keys: &[KeyCode]) -> ButtonInput<KeyCode> {
        let mut b = ButtonInput::<KeyCode>::default();
        for &t in keys {
            b.press(t);
        }
        b
    }

    #[test]
    fn keyboard_map_and_from_game() {
        assert_eq!(GAME_KEYS.len(), KEYBOARD_DEFAULTS.len());
        for (i, t) in GAME_KEYS.iter().enumerate() {
            assert_eq!(
                t.scancode, KEYBOARD_DEFAULTS[i],
                "key {i} ({}) must be the game's scancode",
                t.action
            );
            assert_eq!(t.action, ACTION_NAMES[i], "the name of action {i}");
        }
        assert_eq!(
            KEYBOARD_DEFAULTS,
            [
                0x1e, 0x2c, 0xcb, 0xcd, 0x1f, 0x2d, 0xc8, 0xd0, 0xd2, 0xc9, 0xd1, 0x18, 0x26, 0x17,
                0x25
            ]
        );
    }

    #[test]
    fn game_keys_arrive_to_device() {
        let all: Vec<KeyCode> = PHYSICAL_KEYS.to_vec();
        let d = map_device(&hurry_keys(&all), &Mapping::keyboard());
        let mut loaded: Vec<u8> = (0..=255u8).filter(|&sc| d.keyboard[sc as usize]).collect();
        loaded.sort_unstable();
        let mut expected = KEYBOARD_DEFAULTS.to_vec();
        expected.sort_unstable();
        assert_eq!(loaded, expected, "the 15 keys of the game");
        let d = map_device(
            &hurry_keys(&[KeyCode::KeyW, KeyCode::ShiftLeft]),
            &Mapping::keyboard(),
        );
        assert!(d.keyboard.iter().all(|&v| !v), "W is not a game key");
        let d = map_device(&ButtonInput::<KeyCode>::default(), &Mapping::keyboard());
        assert!(d.keyboard.iter().all(|&v| !v));
    }

    #[test]
    fn key_translation_matches_with_game_map() {
        for (t, key) in GAME_KEYS.iter().zip(PHYSICAL_KEYS) {
            assert_eq!(
                crate::menus::key_scancode(key),
                Some(t.scancode),
                "the key {:?} of action {}",
                key,
                t.action
            );
        }
        assert_eq!(crate::menus::key_scancode(KeyCode::Delete), Some(0xd3));
    }

    #[test]
    fn menu_map_changes_race_key() {
        let mut map = Mapping::keyboard();
        map.bindings[0] = Binding::Key(0x10);
        map.bindings[14] = Binding::Nothing;
        let mut e = synthetic_state();
        apply_map(&mut e.input, &map);
        assert_eq!(e.input.slot, map);
        assert_eq!(e.input.record0, map, "the keyboard is also record 0");

        e.input.device = map_device(&hurry_keys(&[KeyCode::KeyQ]), &map);
        assert!(e.input.device.keyboard[0x10]);
        assert_eq!(e.input.step_inputs().throttle, 0xF00, "Q accelerates");

        let mut e = synthetic_state();
        apply_map(&mut e.input, &map);
        e.input.device = map_device(&hurry_keys(&[KeyCode::KeyA]), &map);
        assert!(
            e.input.device.keyboard.iter().all(|&v| !v),
            "A is no longer in the map"
        );
        assert_eq!(e.input.step_inputs().throttle, 0, "A no longer accelerates");

        let mut e = synthetic_state();
        apply_map(&mut e.input, &map);
        e.input.device = map_device(&hurry_keys(&[KeyCode::KeyK]), &map);
        assert!(e.input.device.keyboard.iter().all(|&v| !v));
        e.input.run_step();
        let i = e.input.step_inputs();
        assert_eq!((i.throttle, i.brake, i.steer), (0, 0, 0));

        assert_eq!(RaceMap::default().0, Mapping::keyboard());
    }

    #[test]
    fn key_turns_axis_pedal_and_gear() {
        let mut e = synthetic_state();
        e.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[0]]);
        assert_eq!(e.input.step_inputs().throttle, 0xF00);
        e.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[1]]);
        let i = e.input.step_inputs();
        assert_eq!(i.brake, 0xF00);
        assert_eq!(i.throttle, 0);
        e.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[2]]);
        assert_eq!(e.input.step_inputs().steer, 0x1000);
        e.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[3]]);
        assert_eq!(e.input.step_inputs().steer, -0x1000);
        e.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[4]]);
        assert_eq!(e.input.run_step().gear, 2, "S goes up from 1 to 2");
        assert_eq!(e.input.run_step().gear, 2, "held, it does not repeat");
        e.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[5]]);
        assert_eq!(e.input.run_step().gear, 1, "X goes down from 2 to 1");
    }

    #[test]
    fn direction_turns_car_to_opposite_sides() {
        let Some(mut state) = crate::simulation::test_real_state() else {
            return;
        };
        let run_step = |state: &mut RaceState, actions: &[u8]| {
            state.input.device = Device::with_keys(actions);
            state.one_step();
            car_heading(&state.car)
        };
        for _ in 0..40 {
            run_step(&mut state, &[KEYBOARD_DEFAULTS[0]]);
        }
        let p0 = state.world_position();
        assert!(
            state.car.speed_mag > 0,
            "the throttle must move the car"
        );
        let mut phase = |key: u8| {
            let mut yaw = 0;
            let mut heading = car_heading(&state.car);
            for i in 0..40 {
                let new = run_step(&mut state, &[KEYBOARD_DEFAULTS[0], key]);
                if i >= 35 {
                    yaw += heading_difference(heading, new);
                }
                heading = new;
            }
            yaw
        };
        let esq = phase(KEYBOARD_DEFAULTS[2]);
        let dir = phase(KEYBOARD_DEFAULTS[3]);
        assert_ne!(esq, 0, "the left arrow must turn the car");
        assert_ne!(dir, 0, "the right arrow must turn the car");
        assert!(
            esq.signum() * dir.signum() < 0,
            "left and right must turn to opposite sides (left {esq}, right {dir})"
        );
        let p1 = state.world_position();
        let d = ((p1[0] - p0[0]).powi(2) + (p1[2] - p0[2]).powi(2)).sqrt();
        assert!(d > 0.5, "the car should have moved (moved {d:.3} E)");
    }

    #[test]
    fn lf09_gear_behind_by_brake_is_lap_with_throttle() {
        for automatic in [false, true] {
            let Some(mut state) = crate::simulation::test_real_state() else {
                return;
            };
            state.input.automatic = automatic;
            let local = |e: &crate::simulation::RaceState| {
                lm24_data::car_traction::world_velocity_to_local(&e.car.orient, e.car.vel)
            };
            let p0 = state.world_position();
            for _ in 0..150 {
                state.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[1]]);
                state.one_step();
            }
            let l = local(&state);
            let p1 = state.world_position();
            println!(
                "auto={automatic} brake 5 s: gear={} rpm={} local={l:?} p0={p0:?} p1={p1:?}",
                state.car.gear, state.engine.rpm
            );
            assert_eq!(state.car.gear, 0, "auto={automatic}: the brake at a standstill engages reverse");
            assert!(l[2] < -300, "auto={automatic}: should go back: {l:?}");
            let d = ((p1[0] - p0[0]).powi(2) + (p1[2] - p0[2]).powi(2)).sqrt();
            assert!(d > 0.05, "auto={automatic}: the car should go back: {p0:?} -> {p1:?}");
            let mut saw_1a = None;
            let mut previous = l[2];
            for i in 0..300 {
                if state.collision.wall_contact.is_some() {
                    break;
                }
                state.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[0]]);
                state.one_step();
                let v = local(&state)[2];
                if state.car.gear == 0 {
                    assert!(
                        v >= previous - 60,
                        "auto={automatic} step {i}: the throttle should brake the reverse ({previous} -> {v})"
                    );
                } else if saw_1a.is_none() {
                    saw_1a = Some((i, v));
                }
                previous = v;
            }
            let l = local(&state);
            println!(
                "auto={automatic} throttle: 1st at {saw_1a:?}, end gear={} local={l:?}",
                state.car.gear
            );
            let (_, v_in_swap) = saw_1a.expect("the throttle should go back to 1st");
            assert!(
                v_in_swap > -1500,
                "auto={automatic}: only goes back to 1st almost stopped ({v_in_swap})"
            );
            assert!(state.car.gear >= 1 && l[2] > 300, "auto={automatic}: moves forward: {l:?}");
        }
    }

    #[test]
    fn lf09_x_in_1a_does_not_put_re() {
        let Some(mut state) = crate::simulation::test_real_state() else {
            return;
        };
        state.input.automatic = false;
        assert_eq!(state.car.gear, 1);
        state.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[5]]);
        state.one_step();
        state.input.device = Device::with_keys(&[]);
        state.one_step();
        assert_eq!(state.car.gear, 1, "X in 1st does not go down");
    }

    #[test]
    fn plane_uses_only_game_actions() {
        assert_eq!(INPUT_PLAN[0].from, 0.0);
        for (i, f) in INPUT_PLAN.iter().enumerate() {
            assert!(f.until > f.from, "phase {} must have a duration", f.name);
            if i > 0 {
                assert_eq!(f.from, INPUT_PLAN[i - 1].until, "chained phases");
            }
            for action in f.actions {
                assert!(
                    action_scancode(action).is_some(),
                    "the action {action} does not exist in the game's map"
                );
            }
            assert!(!action_text(f.actions).contains('?'));
        }
        assert_eq!(
            INPUT_PLAN[INPUT_PLAN.len() - 1].until,
            PLANE_END
        );
    }

    #[test]
    fn free_camera_only_turns_on_with_variable() {
        assert!(!free_camera(None));
        assert!(!free_camera(Some("0")));
        assert!(!free_camera(Some("yes")));
        assert!(free_camera(Some("1")));
        assert!(free_camera(Some(" 1 ")));
    }

    #[test]
    fn without_ini_has_no_notice() {
        let root = std::path::Path::new("C:\\__lm24_nao_existe__");
        assert!(ini_notice(root).is_none());
    }

    #[test]
    fn short_lap_heading_difference() {
        assert_eq!(heading_difference(0, 0), 0);
        assert_eq!(heading_difference(0, 100), 100);
        assert_eq!(heading_difference(0, ANGLE_FULL - 100), -100);
        assert_eq!(heading_difference(ANGLE_FULL - 100, 0), 100);
        assert_eq!(heading_difference(0, ANGLE_FULL / 2), -ANGLE_FULL / 2);
    }
}
