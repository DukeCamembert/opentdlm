//! The saved pad and wheel maps (improvement over the original). The original `lemans.ini` stores
//! each action in one byte, enough only for 32 buttons and the X and Y axes; these maps hold more.
//! They go in the rewrite's own ini ([`crate::profile::improvement_path`]), one binding per line:
//!
//! ```text
//! wheel 0 axis 2 +
//! wheel 4 button 12
//! wheel 11 pov 0 9000
//! wheel sens 4096 4096 0 0
//! wheel ffb 1
//! active wheel
//! ```
//!
//! The devices are `controller`, `wheel` and `keyboard`; the bindings `key`, `mouse`, `button`,
//! `pov`, `axis` and `none`.

use lm24_engine::input::{Binding, Mapping, Rule, Sense};
use lm24_engine::frontend::{MapDevice, Options};

fn write(name: &str, m: &Mapping, s: &mut String) {
    use std::fmt::Write;
    for (i, l) in m.bindings.iter().enumerate() {
        let _ = match *l {
            Binding::Nothing => writeln!(s, "{name} {i} none"),
            Binding::Key(t) => writeln!(s, "{name} {i} key {t}"),
            Binding::Mouse(b) => writeln!(s, "{name} {i} mouse {b}"),
            Binding::Button(b) => writeln!(s, "{name} {i} button {b}"),
            Binding::Pov { index, direction } => writeln!(s, "{name} {i} pov {index} {direction}"),
            Binding::Axis { axis, sense, .. } => {
                let sign = if sense == Sense::Positive { '+' } else { '-' };
                writeln!(s, "{name} {i} axis {axis} {sign}")
            }
        };
    }
    let _ = writeln!(s, "{name} sens {} {} {} {}", m.sens_x, m.sens_y, m.dead_zone_x, m.dead_zone_y);
    let _ = writeln!(s, "{name} ffb {}", u8::from(m.ffb_on));
}

/// Reads one line into the map; a line that is not understood changes nothing.
fn read_line(p: &[&str], m: &mut Mapping) -> Option<()> {
    let n = |i: usize| p.get(i)?.parse::<i32>().ok();
    let b = |i: usize| u8::try_from(n(i)?).ok();
    match *p.first()? {
        "sens" => {
            let v = [n(1)?, n(2)?, n(3)?, n(4)?];
            if v[0] > 0 && v[1] > 0 {
                (m.sens_x, m.sens_y, m.dead_zone_x, m.dead_zone_y) = (v[0], v[1], v[2], v[3]);
            }
        }
        "ffb" => m.ffb_on = n(1)? != 0,
        action => {
            let action: usize = action.parse().ok()?;
            let rule = match action {
                0 | 1 => Rule::Pedal,
                2 | 3 => Rule::Direction,
                _ => Rule::Generic,
            };
            let l = match *p.get(1)? {
                "none" => Binding::Nothing,
                "key" => Binding::Key(b(2)?),
                "mouse" => Binding::Mouse(b(2)?),
                "button" => Binding::Button(b(2)?),
                "pov" => Binding::Pov { index: b(2)?, direction: n(3)? },
                "axis" => {
                    let sense = if *p.get(3)? == "+" { Sense::Positive } else { Sense::Negative };
                    Binding::Axis { axis: b(2)?, sense, rule }
                }
                _ => return None,
            };
            *m.bindings.get_mut(action)? = l;
        }
    }
    Some(())
}

/// The lines of both maps.
pub fn text(o: &Options) -> String {
    let mut s = String::new();
    write("controller", &o.controller_controls, &mut s);
    write("wheel", &o.steering_wheel_controls, &mut s);
    s.push_str(match o.preferred_device {
        MapDevice::Keyboard => "active keyboard\n",
        MapDevice::Controller => "active controller\n",
        MapDevice::SteeringWheel => "active wheel\n",
    });
    s
}

/// Applies one line of the file to the options; lines that are not from the maps change nothing.
pub fn apply_line(line: &str, o: &mut Options) {
    let p: Vec<&str> = line.split_whitespace().collect();
    match p.split_first() {
        // The old factory map put an action on the touchpad, which does not reach the game.
        Some((&"controller", [action, "button", "13"])) => {
            let m = &mut o.controller_controls;
            let action = action.parse::<usize>().ok().filter(|&i| i < m.bindings.len());
            if let Some(i) = action {
                let new = Mapping::controller().bindings[i];
                let used = m.bindings.iter().enumerate().any(|(j, l)| j != i && *l == new);
                m.bindings[i] = if used { Binding::Nothing } else { new };
            }
            None
        }
        Some((&"controller", r)) => read_line(r, &mut o.controller_controls),
        Some((&"wheel", r)) => read_line(r, &mut o.steering_wheel_controls),
        Some((&"active", [a])) => {
            match *a {
                "keyboard" => o.preferred_device = MapDevice::Keyboard,
                "controller" => o.preferred_device = MapDevice::Controller,
                "wheel" => o.preferred_device = MapDevice::SteeringWheel,
                _ => {}
            }
            None
        }
        _ => None,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, o: &mut Options) {
        text.lines().for_each(|l| apply_line(l, o));
    }

    #[test]
    fn that_if_saves_and_that_if_le() {
        let mut o = Options::default();
        o.steering_wheel_controls.bindings[4] = Binding::Button(40);
        o.steering_wheel_controls.bindings[6] = Binding::Nothing;
        o.steering_wheel_controls.ffb_on = false;
        o.steering_wheel_controls.dead_zone_x = 0x28;
        o.controller_controls.bindings[5] = Binding::Pov { index: 0, direction: 9000 };
        let mut read = Options::default();
        for a in [MapDevice::Keyboard, MapDevice::Controller, MapDevice::SteeringWheel] {
            o.preferred_device = a;
            apply(&text(&o), &mut read);
            assert_eq!(read.preferred_device, a);
        }
        assert_eq!(read.steering_wheel_controls, o.steering_wheel_controls);
        assert_eq!(read.controller_controls, o.controller_controls);
    }

    #[test]
    fn saved_touchpad_passes_to_factory_button_if_is_free() {
        let mut o = Options::default();
        apply("controller 10 button 13\nwheel 4 button 13", &mut o);
        assert_eq!(o.controller_controls, Mapping::controller());
        assert_eq!(o.steering_wheel_controls.bindings[4], Binding::Button(13), "only on the gamepad");
        apply("controller 4 button 8\ncontroller 10 button 13\ncontroller 99 button 13", &mut o);
        assert_eq!(o.controller_controls.bindings[4], Binding::Button(8));
        assert_eq!(o.controller_controls.bindings[10], Binding::Nothing);
    }

    #[test]
    fn one_spoiled_file_leaves_factory_maps() {
        let mut o = Options::default();
        apply("wheel 99 button 1\nwheel 4 button 999\nwheel\njunk\nwheel sens 0 0 0 0\nactive\nactive junk", &mut o);
        assert_eq!(o.steering_wheel_controls, Mapping::modern_steering_wheel());
        assert_eq!(o.preferred_device, MapDevice::SteeringWheel);
    }
}
