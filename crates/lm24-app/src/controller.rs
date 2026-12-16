//! The pad (DS4 or Xbox) alongside the keyboard (improvement over the original).
//!
//! The original reads one controller at a time (the one chosen on line 0 of screen 3, through the
//! DirectInput of `keydll.dll`). Here the keyboard always works and line 0 chooses what drives
//! alongside it, the pad or the wheel (`Options::active_device`). In the menus the pad always
//! works. Bevy reads the pad (gilrs, through `Windows.Gaming.Input`); here the reading goes to the
//! engine's `Device`, with the DirectInput button order.

use bevy::input::gamepad::{Gamepad, GamepadAxis, GamepadButton};
use bevy::prelude::*;
use lm24_engine::frontend::{Input, ControllerFamily};
use lm24_engine::input::{
    is_steering_wheel, Device, Binding, Mapping, Rule, Sense, MAX_AXIS, AXIS_RX, AXIS_RY, AXIS_RZ, AXIS_X, AXIS_Y, AXIS_Z,
    LOW_POV, CENTERED_POV, POV_TOP, RIGHT_POV, LEFT_POV,
};

/// The × button (A on the Xbox; the menus' *confirm*).
pub const CROSS_BUTTON: usize = 1;
/// The ○ button (B on the Xbox; the menus' *back*).
pub const CIRCLE_BUTTON: usize = 2;
/// The *Options* button (*Menu* on the Xbox; the race's `Esc`: opens and closes the pause).
pub const OPTIONS_BUTTON: usize = 9;

/// The stick threshold to count as a direction in the menus.
const STICK_THRESHOLD: f32 = 0.5;

/// The DS4 buttons in DirectInput order (the index is the button 0..12).
pub const DS4_BUTTONS: [GamepadButton; 13] = [
    GamepadButton::West,          // 0 □
    GamepadButton::South,         // 1 ×
    GamepadButton::East,          // 2 ○
    GamepadButton::North,         // 3 △
    GamepadButton::LeftTrigger,   // 4 L1
    GamepadButton::RightTrigger,  // 5 R1
    GamepadButton::LeftTrigger2,  // 6 L2
    GamepadButton::RightTrigger2, // 7 R2
    GamepadButton::Select,        // 8 Share
    GamepadButton::Start,         // 9 Options
    GamepadButton::LeftThumb,     // 10 L3
    GamepadButton::RightThumb,    // 11 R3
    GamepadButton::Mode,          // 12 PS
];

/// A reading of the pad, in plain values (so that it can be tested without Bevy).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ControllerReading {
    /// Left stick, `−1..1` (X right, Y up, like Bevy).
    pub left: (f32, f32),
    /// Right stick, `−1..1` (same).
    pub right: (f32, f32),
    /// L2 e R2, `0..1`.
    pub triggers: (f32, f32),
    /// The 13 buttons in DirectInput order ([`DS4_BUTTONS`]).
    pub buttons: [bool; 13],
    /// The d-pad: up, down, left, right.
    pub cross: [bool; 4],
}

impl ControllerReading {
    /// The pause menu keys made by the pad (improvement; the original only reads the keyboard
    /// there, `FUN_00472f80`).
    pub fn load_in_pause(&self, d: &mut Device) {
        use crate::start::key;
        let [top, low, esq, dir] = self.directions();
        for (loaded, t) in [
            (top, key::TOP_ARROW),
            (low, key::LOW_ARROW),
            (esq, key::ESQ_ARROW),
            (dir, key::DIR_ARROW),
            (self.buttons[CROSS_BUTTON], key::CONFIRM),
            (self.buttons[CIRCLE_BUTTON], key::ESC),
        ] {
            if loaded {
                d.load_key(t as u8);
            }
        }
    }

    /// Reads a Bevy pad.
    pub fn from_gamepad(g: &Gamepad) -> Self {
        let axis = |a: GamepadAxis| g.get(a).unwrap_or(0.0);
        let mut buttons = [false; 13];
        for (b, &bevy) in buttons.iter_mut().zip(DS4_BUTTONS.iter()) {
            *b = g.pressed(bevy);
        }
        ControllerReading {
            left: (axis(GamepadAxis::LeftStickX), axis(GamepadAxis::LeftStickY)),
            right: (axis(GamepadAxis::RightStickX), axis(GamepadAxis::RightStickY)),
            triggers: (
                g.get(GamepadButton::LeftTrigger2).unwrap_or(0.0),
                g.get(GamepadButton::RightTrigger2).unwrap_or(0.0),
            ),
            buttons,
            cross: [
                g.pressed(GamepadButton::DPadUp),
                g.pressed(GamepadButton::DPadDown),
                g.pressed(GamepadButton::DPadLeft),
                g.pressed(GamepadButton::DPadRight),
            ],
        }
    }

    /// The d-pad direction in hundredths of a degree (DirectInput's 8-point hat), or
    /// [`CENTERED_POV`].
    pub fn pov(&self) -> i32 {
        let [top, low, esq, dir] = self.cross;
        let v = (top as i32 - low as i32, dir as i32 - esq as i32);
        match v {
            (1, 0) => POV_TOP,
            (1, 1) => 4500,
            (0, 1) => RIGHT_POV,
            (-1, 1) => 13500,
            (-1, 0) => LOW_POV,
            (-1, -1) => 22500,
            (0, -1) => LEFT_POV,
            (1, -1) => 31500,
            _ => CENTERED_POV,
        }
    }

    /// Puts this reading in the axes, buttons and POV of `d` (the keyboard of `d` does not change).
    pub fn load_in_device(&self, d: &mut Device) {
        let scale = |v: f32| (v.clamp(-1.0, 1.0) * MAX_AXIS as f32).round() as i32;
        d.axes[AXIS_X] = scale(self.left.0);
        d.axes[AXIS_Y] = scale(-self.left.1);
        d.axes[AXIS_Z] = scale(self.right.0);
        d.axes[AXIS_RZ] = scale(-self.right.1);
        d.axes[AXIS_RX] = scale(self.triggers.0.max(0.0));
        d.axes[AXIS_RY] = scale(self.triggers.1.max(0.0));
        for (i, &b) in self.buttons.iter().enumerate() {
            d.buttons[i] = b;
        }
        d.pov[0] = self.pov();
        d.analog = true;
    }

    /// The four menu directions (up, down, left, right): the d-pad or the left stick past the
    /// threshold.
    pub fn directions(&self) -> [bool; 4] {
        let (x, y) = self.left;
        [
            self.cross[0] || y > STICK_THRESHOLD,
            self.cross[1] || y < -STICK_THRESHOLD,
            self.cross[2] || x < -STICK_THRESHOLD,
            self.cross[3] || x > STICK_THRESHOLD,
        ]
    }

    /// Is anything pressed (a button, the d-pad, a trigger or a stick off centre)?
    pub fn active(&self) -> bool {
        const THRESHOLD: f32 = 0.5;
        self.buttons.iter().any(|&b| b)
            || self.cross.iter().any(|&b| b)
            || self.triggers.0 > THRESHOLD
            || self.triggers.1 > THRESHOLD
            || [self.left.0, self.left.1, self.right.0, self.right.1]
                .iter()
                .any(|v| v.abs() > THRESHOLD)
    }
}

/// The pad connected in this frame (with several, the last one used), or `None`.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct ControllerOn {
    /// The reading of this frame.
    pub reading: Option<ControllerReading>,
    /// The name given by the system (`Wireless Controller` on the DS4).
    pub name: Option<String>,
    /// The brand, for the glyph symbols.
    pub family: ControllerFamily,
    /// Which of Bevy's pads it is.
    device: Option<Entity>,
    /// The reading of the previous frame (for the just-pressed test).
    pub previous: Option<ControllerReading>,
    /// The pad is in use: the last device touched was the pad (and not the keyboard). The menus
    /// then show its symbols.
    pub in_use: bool,
    /// The buttons already held when the pause opened or closed: neither the race nor the pause
    /// menu sees them until released.
    held: [bool; 13],
    /// The race was paused in the previous frame.
    in_pause: bool,
    /// *Controller Type* of screen 3 chose another device: the pad only works in the menus.
    pub outside_race: bool,
}

impl ControllerOn {
    /// Follows the race pause (once per frame), to hold the buttons.
    pub fn follow_pause(&mut self, in_pause: bool) {
        let buttons = self.reading.map(|l| l.buttons).unwrap_or_default();
        if in_pause != self.in_pause {
            self.in_pause = in_pause;
            self.held = buttons;
        } else {
            for (p, b) in self.held.iter_mut().zip(buttons) {
                *p &= b;
            }
        }
    }

    /// The reading for the race, without the held buttons. The axes (triggers and sticks) stay.
    pub fn race_reading(&self) -> Option<ControllerReading> {
        let mut l = self.reading.filter(|_| !self.outside_race)?;
        for (b, p) in l.buttons.iter_mut().zip(self.held) {
            *b &= !p;
        }
        Some(l)
    }

    /// Was button `b` (DirectInput index) pressed in this frame?
    pub fn played(&self, b: usize) -> bool {
        let now = self.reading.is_some_and(|l| l.buttons[b]);
        let before = self.previous.is_some_and(|l| l.buttons[b]);
        now && !before
    }

    /// Consumes the presses of this frame.
    pub fn consume_touches(&mut self) {
        self.previous = self.reading;
    }

    /// Did direction `i` (0 up, 1 down, 2 left, 3 right) start in this frame?
    fn played_direction(&self, i: usize) -> bool {
        let now = self.reading.is_some_and(|l| l.directions()[i]);
        let before = self.previous.is_some_and(|l| l.directions()[i]);
        now && !before
    }

    /// What the pad asks the menus, like [`crate::menus::keyboard_input`]: × confirms, ○ goes back,
    /// the d-pad or the stick moves.
    pub fn menus_input(&self) -> Input {
        if self.played(CROSS_BUTTON) {
            Input::Confirm
        } else if self.played(CIRCLE_BUTTON) {
            Input::Return
        } else if self.played_direction(0) {
            Input::Top
        } else if self.played_direction(1) {
            Input::Low
        } else if self.played_direction(2) {
            Input::Left
        } else if self.played_direction(3) {
            Input::Right
        } else {
            Input::Nothing
        }
    }

    /// The capture of screen 5 for the pad map: the first thing on the pad that started in this
    /// frame.
    pub fn played_binding(&self, action: usize) -> Option<Binding> {
        let now = self.reading?;
        let before = self.previous.unwrap_or_default();
        let rule = match action {
            0 | 1 => Rule::Pedal,
            2 | 3 => Rule::Direction,
            _ => Rule::Generic,
        };
        let axis = |axis: usize, sense: Sense| Binding::Axis {
            axis: axis as u8,
            sense,
            rule,
        };
        let passed = |a: f32, b: f32| a > STICK_THRESHOLD && b <= STICK_THRESHOLD;
        if passed(now.triggers.0, before.triggers.0) {
            return Some(axis(AXIS_RX, Sense::Positive));
        }
        if passed(now.triggers.1, before.triggers.1) {
            return Some(axis(AXIS_RY, Sense::Positive));
        }
        for (i, (&b, &a)) in now.buttons.iter().zip(before.buttons.iter()).enumerate() {
            if b && !a && i != 6 && i != 7 {
                return Some(Binding::Button(i as u8));
            }
        }
        let povs = [POV_TOP, LOW_POV, LEFT_POV, RIGHT_POV];
        for (i, &d) in povs.iter().enumerate() {
            if now.cross[i] && !before.cross[i] {
                return Some(Binding::Pov { index: 0, direction: d });
            }
        }
        // The sticks in the DirectInput direction (Y up = negative).
        let sticks = [
            (now.left.0, before.left.0, AXIS_X, false),
            (now.left.1, before.left.1, AXIS_Y, true),
            (now.right.0, before.right.0, AXIS_Z, false),
            (now.right.1, before.right.1, AXIS_RZ, true),
        ];
        for (v, a, e, inverted) in sticks {
            let (v, a) = if inverted { (-v, -a) } else { (v, a) };
            if passed(v, a) {
                return Some(axis(e, Sense::Positive));
            }
            if passed(-v, -a) {
                return Some(axis(e, Sense::Negative));
            }
        }
        None
    }

    /// ←/→ held (not only pressed), like [`crate::menus::loaded_arrows`].
    pub fn loaded_arrows(&self) -> (bool, bool) {
        let d = self.reading.map(|l| l.directions()).unwrap_or_default();
        (d[2], d[3])
    }
}

/// The pad map in the race: [`Mapping::controller`].
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct ControllerMap(pub Mapping);

impl Default for ControllerMap {
    fn default() -> Self {
        ControllerMap(Mapping::controller())
    }
}

/// The brand of a pad, by the USB vendor or the name. Anything not from Sony gets the Xbox symbols.
pub fn controller_family(vendor: Option<u16>, name: Option<&str>) -> ControllerFamily {
    const SONY: u16 = 0x054c;
    const MICROSOFT: u16 = 0x045e;
    let name = name.unwrap_or("").to_ascii_lowercase();
    let from_sony = ["ps3", "ps4", "ps5", "playstation", "dualshock", "dualsense"]
        .iter()
        .any(|p| name.contains(p))
        || name == "wireless controller";
    match vendor {
        Some(SONY) => ControllerFamily::PlayStation,
        Some(MICROSOFT) => ControllerFamily::Xbox,
        _ if from_sony => ControllerFamily::PlayStation,
        _ => ControllerFamily::Xbox,
    }
}

/// With several pads connected, which one is read: the current one stays while it is used or no
/// other is touched.
fn choose_controller(now: Option<Entity>, list: &[(Entity, bool)]) -> Option<Entity> {
    let current = list.iter().find(|(e, _)| Some(*e) == now);
    current
        .filter(|(_, active)| *active)
        .or_else(|| list.iter().find(|(_, active)| *active))
        .or(current)
        .or_else(|| list.first())
        .map(|(e, _)| *e)
}

/// System: reads the Bevy pad in use (wheels are left out) into [`ControllerOn`].
pub fn read_controller(
    controls: Query<(Entity, &Gamepad, Option<&Name>)>,
    keys: Res<ButtonInput<KeyCode>>,
    mut on: ResMut<ControllerOn>,
) {
    let previous = on.reading;
    let list: Vec<(Entity, bool)> = controls
        .iter()
        .filter(|(_, g, name)| !is_steering_wheel(g.vendor_id(), name.map(|n| n.as_str())))
        .map(|(e, g, _)| (e, ControllerReading::from_gamepad(g).active()))
        .collect();
    let chosen = choose_controller(on.device, &list).and_then(|e| controls.get(e).ok());
    let new = match chosen {
        Some((e, g, name)) => {
            let reading = ControllerReading::from_gamepad(g);
            let name = name.map(|n| n.as_str());
            let family = controller_family(g.vendor_id(), name);
            if on.device != Some(e) {
                let (v, p) = (g.vendor_id().unwrap_or(0), g.product_id().unwrap_or(0));
                println!("pad: {} ({v:04x}:{p:04x}), glyphs {family:?}", name.unwrap_or("?"));
            }
            ControllerOn {
                reading: Some(reading),
                name: name.map(str::to_string),
                family,
                device: Some(e),
                previous,
                in_use: in_use(
                    on.in_use,
                    keys.get_just_pressed().next().is_some(),
                    reading.active() && Some(reading) != previous,
                ),
                held: on.held,
                in_pause: on.in_pause,
                outside_race: on.outside_race,
            }
        }
        None => ControllerOn {
            in_pause: on.in_pause,
            outside_race: on.outside_race,
            ..Default::default()
        },
    };
    if *on != new {
        *on = new;
    }
}

/// The pad becomes active when touched, and stops being so when a key is pressed.
pub fn in_use(before: bool, played_key: bool, moved_controller: bool) -> bool {
    if played_key {
        false
    } else {
        before || moved_controller
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::input::InputState;

    fn with(f: impl FnOnce(&mut ControllerReading)) -> Device {
        let mut l = ControllerReading::default();
        f(&mut l);
        let mut d = Device::new();
        l.load_in_device(&mut d);
        d
    }

    #[test]
    fn axes_follow_directinput() {
        let d = with(|l| {
            l.left = (1.0, 1.0);
            l.triggers = (0.0, 1.0);
        });
        assert_eq!(d.axes[AXIS_X], MAX_AXIS);
        assert_eq!(d.axes[AXIS_Y], -MAX_AXIS, "up is negative");
        assert_eq!(d.axes[AXIS_RY], MAX_AXIS, "R2 fully pressed");
        assert_eq!(d.axes[AXIS_RX], 0, "L2 released stays at 0");
    }

    #[test]
    fn n8_point_rosette_cross() {
        let pov = |c: [bool; 4]| ControllerReading { cross: c, ..Default::default() }.pov();
        assert_eq!(pov([false; 4]), CENTERED_POV);
        assert_eq!(pov([true, false, false, false]), POV_TOP);
        assert_eq!(pov([false, false, false, true]), RIGHT_POV);
        assert_eq!(pov([true, false, false, true]), 4500);
        assert_eq!(pov([false, true, true, false]), 22500);
    }

    #[test]
    fn ds4_drives_to_keyboard_side() {
        let mut e = InputState::new(Mapping::keyboard());
        e.controller = Some(ControllerMap::default().0);

        e.device = with(|l| {
            l.triggers = (0.0, 1.0);
            l.left = (-1.0, 0.0);
        });
        let a = e.run_step();
        assert!(a.throttle > 0, "R2 accelerates");
        assert_eq!(a.brake, 0);
        assert!(a.direction > 0, "the stick to the left steers left");

        e.device = with(|l| l.buttons[1] = true);
        assert!(e.run_step().go_up, "× shifts up");

        e.device = with(|l| l.triggers = (1.0, 0.0));
        assert!(e.run_step().brake > 0, "L2 brakes");

        let mut d = with(|_| {});
        d.load_key(0x2c);
        e.device = d;
        assert!(e.run_step().brake > 0, "Z brakes with the DS4 connected");
    }

    #[test]
    fn in_menus_x_confirms_circle_lap_and_cross_only_count_touch() {
        let mut l = ControllerReading::default();
        let mut c = ControllerOn { reading: Some(l), ..Default::default() };
        assert_eq!(c.menus_input(), Input::Nothing);
        l.buttons[CROSS_BUTTON] = true;
        c.previous = c.reading.replace(l);
        assert_eq!(c.menus_input(), Input::Confirm);
        c.previous = c.reading;
        assert_eq!(c.menus_input(), Input::Nothing, "holding does not repeat");
        l.buttons[CROSS_BUTTON] = false;
        l.buttons[CIRCLE_BUTTON] = true;
        c.previous = c.reading.replace(l);
        assert_eq!(c.menus_input(), Input::Return);
        let l = ControllerReading { left: (0.0, -0.9), ..Default::default() };
        c.previous = c.reading.replace(l);
        assert_eq!(c.menus_input(), Input::Low, "the stick down");
        let l = ControllerReading { cross: [false, false, true, false], ..Default::default() };
        c.previous = c.reading.replace(l);
        assert_eq!(c.menus_input(), Input::Left);
        assert_eq!(c.loaded_arrows(), (true, false));
    }

    #[test]
    fn screen_5_capture_reads_that_began_in_controller() {
        let before = ControllerReading::default();
        let play = |f: fn(&mut ControllerReading)| {
            let mut l = before;
            f(&mut l);
            ControllerOn { reading: Some(l), previous: Some(before), ..Default::default() }
        };
        assert_eq!(play(|l| l.buttons[3] = true).played_binding(6), Some(Binding::Button(3)));
        let c = play(|l| {
            l.triggers.1 = 1.0;
            l.buttons[7] = true;
        });
        assert_eq!(
            c.played_binding(0),
            Some(Binding::Axis { axis: AXIS_RY as u8, sense: Sense::Positive, rule: Rule::Pedal })
        );
        assert_eq!(
            play(|l| l.left.0 = -0.9).played_binding(2),
            Some(Binding::Axis { axis: AXIS_X as u8, sense: Sense::Negative, rule: Rule::Direction })
        );
        assert_eq!(
            play(|l| l.cross[0] = true).played_binding(11),
            Some(Binding::Pov { index: 0, direction: POV_TOP })
        );
        assert_eq!(play(|_| {}).played_binding(0), None);
    }

    #[test]
    fn screen_3_list_ds4_and_screen_5_shows_glyphs() {
        use lm24_engine::frontend::{Menus, ITEMS_SETS_KEYS};
        let mut m = Menus::new();
        let on = ControllerOn {
            reading: Some(ControllerReading::default()),
            name: Some("Wireless Controller".into()),
            ..Default::default()
        };
        crate::menus::sync_controls(&mut m.options, Some(&on));
        assert_eq!(m.options.controls, ["Keyboard", "Wireless Controller"]);
        assert!(m.options.controller_to_side);
        m.options.setting = lm24_engine::frontend::MapDevice::Controller;
        let line = crate::menus::translated_text(&m, &ITEMS_SETS_KEYS[4]);
        assert_eq!(line, format!("Gear Up - {}", crate::glyphs::Glyph::Cross.char()));
        crate::menus::sync_controls(&mut m.options, Some(&ControllerOn::default()));
        assert!(m.options.controls.is_empty());
        assert!(!m.options.edit_controller());
        assert_eq!(crate::menus::translated_text(&m, &ITEMS_SETS_KEYS[0]), "Accelerate - A");
    }

    #[test]
    fn loaded_buttons_to_open_or_close_pause_do_not_count_until_if_release() {
        let with = |cross: bool| {
            let mut l = ControllerReading::default();
            l.buttons[CROSS_BUTTON] = cross;
            Some(l)
        };
        let see = |c: &ControllerOn| c.race_reading().unwrap().buttons[CROSS_BUTTON];
        let mut c = ControllerOn { reading: with(true), ..Default::default() };
        c.follow_pause(false);
        assert!(see(&c), "in the race it counts");
        for in_pause in [true, false] {
            c.reading = with(true);
            c.follow_pause(in_pause);
            assert!(!see(&c));
            c.follow_pause(in_pause);
            assert!(!see(&c), "holding does not release");
            c.reading = with(false);
            c.follow_pause(in_pause);
            c.reading = with(true);
            c.follow_pause(in_pause);
            assert!(see(&c), "released and pressed again, it counts");
        }
    }

    #[test]
    fn last_moved_device_decides_glyphs() {
        assert!(!in_use(false, false, false));
        assert!(in_use(false, false, true), "touching the pad");
        assert!(in_use(true, false, false), "stays until a key is pressed");
        assert!(!in_use(true, true, false), "a key goes back to the keyboard");
    }

    #[test]
    fn steering_wheel_is_not_controller() {
        assert!(is_steering_wheel(Some(0x346e), Some("MOZA Windows Driver")));
        assert!(is_steering_wheel(None, Some("Some Racing Wheel")));
        assert!(!is_steering_wheel(Some(0x054c), Some("PS4 Controller")));
        assert!(!is_steering_wheel(None, None));
    }

    #[test]
    fn controller_mark_decides_symbols() {
        use ControllerFamily::{PlayStation, Xbox};
        for (vendor, name, mark) in [
            (Some(0x054c), Some("PS4 Controller"), PlayStation),
            (Some(0x054c), None, PlayStation),
            (None, Some("Wireless Controller"), PlayStation),
            (Some(0x0f0d), Some("HORI PS4 Pad"), PlayStation),
            (Some(0x045e), Some("Xbox Wireless Controller"), Xbox),
            (Some(0x045e), Some("Controller (XBOX 360 For Windows)"), Xbox),
            (Some(0x046d), Some("Controller (Gamepad F310)"), Xbox),
            (None, None, Xbox),
        ] {
            assert_eq!(controller_family(vendor, name), mark, "{vendor:04x?} {name:?}");
        }
    }

    #[test]
    fn controller_xbox_enters_with_its_glyphs() {
        use crate::glyphs::{footer_if, Glyph};
        use bevy::input::gamepad::{GamepadConnection, GamepadConnectionEvent};
        use lm24_engine::frontend::{MapDevice, Menus, ITEMS_SETS_KEYS};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin))
            .init_resource::<ControllerOn>()
            .add_systems(Update, read_controller);
        let turn_on = |app: &mut App, name: &str, vendor| {
            let e = app.world_mut().spawn_empty().id();
            app.world_mut().write_message(GamepadConnectionEvent::new(
                e,
                GamepadConnection::Connected {
                    name: name.into(),
                    vendor_id: Some(vendor),
                    product_id: Some(1),
                },
            ));
            app.update();
            e
        };
        let xbox = turn_on(&mut app, "Xbox Wireless Controller", 0x045e);
        let see = |app: &App| app.world().resource::<ControllerOn>().clone();
        assert_eq!((see(&app).family, see(&app).device), (ControllerFamily::Xbox, Some(xbox)));

        let mut m = Menus::new();
        crate::menus::sync_controls(&mut m.options, Some(&see(&app)));
        m.options.setting = MapDevice::Controller;
        m.options.controller_glyphs = true;
        let line = |m: &Menus, i: usize| crate::menus::translated_text(m, &ITEMS_SETS_KEYS[i]);
        assert_eq!(line(&m, 4), format!("Gear Up - {}", Glyph::Letter(0).char()), "A");
        assert_eq!(line(&m, 5), format!("Gear Down - {}", Glyph::Letter(2).char()), "X");
        assert_eq!(line(&m, 10), format!("Rev Down - {}", Glyph::View.char()));
        assert_eq!(
            footer_if("Esc - Back".into(), m.options.glyph_family()),
            format!("{} Back", Glyph::Letter(1).char())
        );

        let ds4 = turn_on(&mut app, "PS4 Controller", 0x054c);
        assert_eq!(see(&app).device, Some(xbox), "connecting another one changes nothing");
        assert_eq!(
            [choose_controller(Some(xbox), &[(xbox, false), (ds4, true)]),
             choose_controller(Some(xbox), &[(ds4, true), (xbox, true)]),
             choose_controller(Some(ds4), &[(xbox, false), (ds4, false)]),
             choose_controller(Some(ds4), &[(xbox, false)]),
             choose_controller(Some(ds4), &[])],
            [Some(ds4), Some(xbox), Some(ds4), Some(xbox), None]
        );
        app.world_mut().despawn(xbox);
        app.update();
        assert_eq!(see(&app).family, ControllerFamily::PlayStation);
    }

    #[test]
    fn one_stopped_controller_not_this_active() {
        assert!(!ControllerReading::default().active());
        assert!(ControllerReading { cross: [true, false, false, false], ..Default::default() }.active());
        assert!(!ControllerReading { left: (0.1, -0.2), ..Default::default() }.active());
    }
}
