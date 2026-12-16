//! Pure parts of `CarDynamics` (`0x474700`): smoke flags, aerodynamic drag and angle wrap.

/// Flags `car+0x1e9c/1e9d/1e9e` written by `CarDynamics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SmokeFlags {
    pub f1e9c: bool,
    pub f1e9d: bool,
    pub f1e9e: bool,
}

/// The sum of the 6 pairs and `car+0x2094` (`>>12`) → flags. `cvar6_1e9c_previous` = value of
/// `1e9c` before being cleared.
pub fn smoke_flags(local_34: i32, car_2094: i32, cvar6_1e9c_previous: bool) -> SmokeFlags {
    let mut f = SmokeFlags::default();
    if local_34 >= 0xfb {
        if !cvar6_1e9c_previous {
            f.f1e9e = true;
        }
        f.f1e9c = true;
    } else if local_34 >= 0xc9 {
        f.f1e9d = true;
    }
    let s = car_2094 >> 12;
    if s >= 0xfff {
        if !cvar6_1e9c_previous {
            f.f1e9e = true;
        }
        f.f1e9c = true;
    } else if s >= 0xe00 {
        f.f1e9d = true;
    }
    f
}

fn abs_w(v: i32) -> i32 {
    let s = v >> 31;
    (v ^ s).wrapping_sub(s)
}

/// `x|x|` in fixed point: `(|v|>>6)*v >> 12`, or `(v>>12)*(|v|>>6)` above 0x100000.
fn quad(v: i32) -> i32 {
    let a = abs_w(v);
    if a < 0x100001 {
        (a >> 6).wrapping_mul(v) >> 12
    } else {
        (v >> 12).wrapping_mul(a >> 6)
    }
}

fn apply(v: i32, factor: i32, mult: i32) -> i32 {
    let delta = (quad(v).wrapping_mul(factor).wrapping_mul(mult) >> 12).wrapping_neg();
    if abs_w(v) < abs_w(delta) {
        0
    } else {
        v.wrapping_add(delta)
    }
}

/// Quadratic aerodynamic drag. Multipliers 3/6/3; the z axis, when `v >= 0`, uses ×1 as in the
/// original.
pub fn aero_friction(vel: [i32; 3], factor: i32) -> [i32; 3] {
    let mz = if vel[2] < 0 { 3 } else { 1 };
    [
        apply(vel[0], factor, 3),
        apply(vel[1], factor, 6),
        apply(vel[2], factor, mz),
    ]
}

/// `ang -= delta>>6`, wrapping at `[0,0x1000]`.
pub fn angle_lap(ang: i32, delta: i32) -> i32 {
    let mut a = ang.wrapping_sub(delta >> 6);
    if a < 0 {
        a += 0x1000;
    }
    if a > 0x1000 {
        a -= 0x1000;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundary_smoke_location34() {
        assert_eq!(smoke_flags(0xc8, 0, false), SmokeFlags::default());
        let d = smoke_flags(0xc9, 0, false);
        assert!(d.f1e9d && !d.f1e9c && !d.f1e9e);
        assert!(smoke_flags(0xfa, 0, false).f1e9d);
        let c = smoke_flags(0xfb, 0, false);
        assert!(c.f1e9c && c.f1e9e && !c.f1e9d);
        let c = smoke_flags(0xfb, 0, true);
        assert!(c.f1e9c && !c.f1e9e);
    }

    #[test]
    fn boundary_smoke_2094() {
        assert_eq!(smoke_flags(0, 0xdff << 12, false), SmokeFlags::default());
        assert!(smoke_flags(0, 0xe00 << 12, false).f1e9d);
        assert!(smoke_flags(0, 0xffe << 12, false).f1e9d);
        let c = smoke_flags(0, 0xfff << 12, false);
        assert!(c.f1e9c && c.f1e9e && !c.f1e9d);
        assert!(!smoke_flags(0, 0xfff000, true).f1e9e);
    }

    #[test]
    fn smoke_is_the_or_of_its_sources() {
        let f = smoke_flags(0xc9, 0xfff << 12, true);
        assert!(f.f1e9c && f.f1e9d && !f.f1e9e);
    }

    #[test]
    fn friction_zero_is_factor_zero() {
        assert_eq!(aero_friction([0, 0, 0], 0x1000), [0, 0, 0]);
        assert_eq!(aero_friction([1000, -1000, 5], 0), [1000, -1000, 5]);
    }

    #[test]
    fn value_friction_hand() {
        // v=0x10000: quad=(0x400*0x10000)>>12=0x4000
        // f=0x4000: delta=0x4000*0x4000*3>>12=0x30000 > v → 0
        assert_eq!(aero_friction([0x10000, 0, 0], 0x4000)[0], 0);
        // f=0x1000: delta=0x4000*0x1000*3>>12=0xc000 → 0x4000
        assert_eq!(aero_friction([0x10000, 0, 0], 0x1000)[0], 0x4000);
        // f=0x100: 0x4000*0x100>>12=0x400; delta x=0xc00, y=0x1800, z(+)=0x400, z(-)=0xc00
        assert_eq!(aero_friction([0x10000, 0, 0], 0x100)[0], 0xf400);
        assert_eq!(aero_friction([0, 0x10000, 0], 0x100)[1], 0xe800);
        assert_eq!(aero_friction([-0x10000, 0, 0], 0x100)[0], -0xf400);
        assert_eq!(aero_friction([0, 0, 0x10000], 0x100)[2], 0xfc00);
        assert_eq!(aero_friction([0, 0, -0x10000], 0x100)[2], -0xf400);
    }

    #[test]
    fn friction_big_threshold() {
        assert_eq!(aero_friction([0x100000, 0, 0], 1)[0], 0x100000);
        assert_eq!(aero_friction([0x100001, 0, 0], 1)[0], 0x100001 - 0xc00);
    }

    #[test]
    fn lap_angle() {
        assert_eq!(angle_lap(100, 64), 99);
        assert_eq!(angle_lap(0, 64), 0x1000 - 1);
        assert_eq!(angle_lap(0, 0), 0);
        assert_eq!(angle_lap(0x1000, 0), 0x1000);
        assert_eq!(angle_lap(0x1000, -64), 1);
        assert_eq!(angle_lap(5, 64 * 5), 0);
    }
}
