//! The steering wheel alongside the keyboard and the pad (improvement over the original).
//!
//! The crate `lm24-input-windows` talks to the device (DirectInput) in its own thread; here the
//! reading goes to the engine's [`Device`] and the forces of the step
//! (`Race::steering_wheel_forces`, `FUN_00483a40`) go to the wheel. The original has all this code,
//! but its menu never turns it on.

use bevy::prelude::*;
use lm24_data::car_ffb::FfbOutput;
use lm24_engine::input::{
    apply_ffb, Device, Binding, Mapping, Rule, Sense, MAX_AXIS, AXIS_X, AXIS_THRESHOLD, LOW_POV,
    POV_TOP, RIGHT_POV, LEFT_POV,
};
use lm24_engine::frontend::MapDevice;
use lm24_input_windows::{State, Reading, SystemSteeringWheel};

/// The wheel connected in this frame.
#[derive(Resource)]
pub struct SteeringWheelOn {
    system: SystemSteeringWheel,
    state: State,
    previous: Option<Reading>,
    /// The map of screen 5 (*Define Wheel*), with the *Force Feedback* of screen 3.
    map: Mapping,
    /// The effects are set up in the device.
    with_forces: bool,
    /// The wheel is the active device (*Controller Type* of screen 3). Otherwise it does not act on
    /// the game nor gets forces.
    active: bool,
}

impl SteeringWheelOn {
    /// Starts looking for the wheel.
    pub fn open() -> Self {
        SteeringWheelOn {
            system: SystemSteeringWheel::open(),
            state: State::default(),
            previous: None,
            map: Mapping::modern_steering_wheel(),
            with_forces: false,
            active: false,
        }
    }

    /// The device and the map for the race; `None` if the wheel is not active.
    pub fn to_race(&self) -> Option<(Device, Mapping)> {
        let l = self.state.reading.filter(|_| self.active)?;
        Some((steering_wheel_device(&l, &self.map), self.map.clone()))
    }

    /// Should the race step feed the forces?
    pub fn with_ffb(&self) -> bool {
        self.active && self.state.has_force && self.map.ffb_on
    }

    /// Sends the forces of one step to the device. The first step sets up the effects.
    pub fn apply(&mut self, f: &FfbOutput) {
        if !self.with_forces {
            self.system.forces(true);
            self.with_forces = true;
        }
        apply_ffb(&mut self.system, f);
    }

    /// Releases the wheel.
    fn loose(&mut self) {
        if self.with_forces {
            self.system.forces(false);
            self.with_forces = false;
        }
    }

    /// Was a button of the active wheel pressed in this frame?
    pub fn played_in_a_button(&self) -> bool {
        let (Some(a), Some(b)) = (self.state.reading, self.previous) else {
            return false;
        };
        self.active && a.buttons.iter().zip(b.buttons).any(|(&a, b)| a && !b)
    }

    /// The capture of screen 5: what started moving in this frame, as a binding of the action
    /// `action`.
    pub fn played_binding(&self, action: usize) -> Option<Binding> {
        played_binding(&self.state.reading?, &self.previous?, action)
    }

    /// The buttons and the hat for the race screens (pause, pits), like the original pad.
    pub fn load_in_screens(&self, d: &mut Device) {
        let Some(l) = self.state.reading.filter(|_| self.active) else { return };
        for (to, &b) in d.buttons.iter_mut().zip(l.buttons.iter()) {
            *to |= b;
        }
        let hat = Device { pov: l.pov, ..Device::new() };
        for (direction, axis, v) in [
            (POV_TOP, 1, -MAX_AXIS),
            (LOW_POV, 1, MAX_AXIS),
            (LEFT_POV, 0, -MAX_AXIS),
            (RIGHT_POV, 0, MAX_AXIS),
        ] {
            if hat.pov_in(0, direction) {
                d.axes[axis] = v;
            }
        }
    }
}

/// The reading as the engine's [`Device`]. DirectInput gives the pedals from `−0xFFF` (released) to
/// `+0xFFF`.
pub fn steering_wheel_device(l: &Reading, map: &Mapping) -> Device {
    let mut d = Device { axes: l.axes, pov: l.pov, buttons: l.buttons, analog: true, ..Device::new() };
    for binding in &map.bindings {
        let &Binding::Axis { axis, sense, rule } = binding else { continue };
        let e = usize::from(axis);
        if rule == Rule::Direction || e == AXIS_X {
            continue;
        }
        let Some(&v) = l.axes.get(e) else { continue };
        d.axes[e] = match sense {
            Sense::Positive => (v + MAX_AXIS) / 2,
            Sense::Negative => (v - MAX_AXIS) / 2,
        };
    }
    d
}

/// What started moving between two readings: a button, the hat or an axis past half its travel.
fn played_binding(now: &Reading, before: &Reading, action: usize) -> Option<Binding> {
    if let Some(i) = (0..now.buttons.len()).find(|&i| now.buttons[i] && !before.buttons[i]) {
        return Some(Binding::Button(i as u8));
    }
    let (has, hb) = (
        Device { pov: now.pov, ..Device::new() },
        Device { pov: before.pov, ..Device::new() },
    );
    for direction in [POV_TOP, LOW_POV, LEFT_POV, RIGHT_POV] {
        if has.pov_in(0, direction) && !hb.pov_in(0, direction) {
            return Some(Binding::Pov { index: 0, direction });
        }
    }
    let rule = match action {
        0 | 1 => Rule::Pedal,
        2 | 3 => Rule::Direction,
        _ => Rule::Generic,
    };
    for (i, (&a, &b)) in now.axes.iter().zip(&before.axes).enumerate() {
        // The wheel rests at the centre: half a turn counts. The pedals rest at one end.
        let threshold = if i == AXIS_X { AXIS_THRESHOLD } else { 0 };
        let sense = if a > threshold && b <= threshold {
            Sense::Positive
        } else if a < -threshold && b >= -threshold {
            Sense::Negative
        } else {
            continue;
        };
        return Some(Binding::Axis { axis: i as u8, sense, rule });
    }
    None
}

/// System: brings the reading of the thread, keeps the menus in step with the connected wheel and
/// releases it when it is not driving.
pub fn read_steering_wheel(
    steering_wheel: Option<ResMut<SteeringWheelOn>>,
    menus: Option<ResMut<crate::menus::AppMenus>>,
    race: Option<Res<crate::Race>>,
    mut controller: ResMut<crate::controller::ControllerOn>,
) {
    let Some(mut v) = steering_wheel else { return };
    let new = v.system.state();
    if new.name != v.state.name {
        v.with_forces = false;
    }
    v.previous = std::mem::replace(&mut v.state, new).reading;
    let mut preferred = MapDevice::SteeringWheel;
    if let Some(mut m) = menus {
        let (on, force) = (v.state.name.is_some(), v.state.has_force);
        let o = &m.0.menus.options;
        if o.steering_wheel_to_side != on || o.available_ffb != force {
            let o = &mut m.0.menus.options;
            (o.steering_wheel_to_side, o.available_ffb) = (on, force);
        }
        if v.map != m.0.menus.options.steering_wheel_controls {
            v.map = m.0.menus.options.steering_wheel_controls.clone();
        }
        preferred = m.0.menus.options.preferred_device;
    }
    // The same rule as `Options::active_device`, with what is connected now.
    let drive = preferred.or_on(controller.reading.is_some(), v.state.name.is_some());
    v.active = drive == MapDevice::SteeringWheel;
    let outside = drive != MapDevice::Controller;
    if controller.outside_race != outside {
        controller.outside_race = outside;
    }
    let drive = race.is_some_and(|c| !c.0.player.input.keyboard_in_usage);
    if !drive || !v.with_ffb() {
        v.loose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::input::{InputState, AXIS_RZ, AXIS_SLIDER0, AXIS_Z, PEDAL_CAP};

    fn rest() -> Reading {
        let mut l = Reading { axes: [-MAX_AXIS; 8], ..Default::default() };
        l.axes[AXIS_X] = 0;
        l
    }

    fn run_step(l: Reading) -> lm24_engine::input::PlayerStimulus {
        let m = Mapping::modern_steering_wheel();
        let mut e = InputState::new(Mapping::keyboard());
        e.steering_wheel = Some((steering_wheel_device(&l, &m), m));
        e.run_step()
    }

    #[test]
    fn r5_stopped_does_not_accelerate_nor_brakes_and_pedals_use_travel_all() {
        let a = run_step(rest());
        assert_eq!((a.throttle, a.brake, a.direction, a.clutch), (0, 0, 0, 0));
        let mut l = rest();
        l.axes[AXIS_Z] = 0;
        assert_eq!(run_step(l).throttle, 0x700, "half travel");
        l.axes[AXIS_Z] = MAX_AXIS;
        assert_eq!(run_step(l).throttle, PEDAL_CAP);
        let mut l = rest();
        l.axes[AXIS_RZ] = MAX_AXIS;
        l.axes[AXIS_SLIDER0] = MAX_AXIS;
        let a = run_step(l);
        assert_eq!((a.brake, a.clutch), (PEDAL_CAP, 0x1000));
        let mut l = rest();
        l.axes[AXIS_X] = -0x600;
        assert_eq!(run_step(l).direction, 0x600, "to the left");
    }

    #[test]
    fn one_pedal_to_opposite_also_moves_from_loose_to_background() {
        let mut m = Mapping::modern_steering_wheel();
        let pedal = |sense| Binding::Axis { axis: AXIS_Z as u8, sense, rule: Rule::Pedal };
        m.bindings[0] = pedal(Sense::Negative);
        let mut l = rest();
        l.axes[AXIS_Z] = MAX_AXIS;
        assert_eq!(m.value(1, &steering_wheel_device(&l, &m)), 0);
        let mut background = l;
        background.axes[AXIS_Z] = -MAX_AXIS;
        assert_eq!(m.value(1, &steering_wheel_device(&background, &m)), MAX_AXIS);
        assert_eq!(played_binding(&background, &l, 0), Some(pedal(Sense::Negative)));
    }

    #[test]
    fn capture_reads_that_began_move() {
        let r = rest();
        let play = |f: fn(&mut Reading), action| {
            let mut l = r;
            f(&mut l);
            played_binding(&l, &r, action)
        };
        assert_eq!(play(|_| {}, 0), None);
        assert_eq!(play(|l| l.buttons[40] = true, 4), Some(Binding::Button(40)));
        assert_eq!(play(|l| l.pov[0] = RIGHT_POV, 9), Some(Binding::Pov { index: 0, direction: RIGHT_POV }));
        assert_eq!(
            play(|l| l.axes[AXIS_RZ] = 0x100, 1),
            Some(Binding::Axis { axis: AXIS_RZ as u8, sense: Sense::Positive, rule: Rule::Pedal })
        );
        assert_eq!(play(|l| l.axes[AXIS_X] = 0x300, 2), None, "a small turn does not count");
        assert_eq!(
            play(|l| l.axes[AXIS_X] = -0x900, 2),
            Some(Binding::Axis { axis: AXIS_X as u8, sense: Sense::Negative, rule: Rule::Direction })
        );
    }
}
