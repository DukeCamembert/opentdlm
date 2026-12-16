//! The yaw term of `CarUpdateBodyPlayer` (0x43a6a0): `((car+0x4ac · v_long) >> 12 · z_mul / L << 12
//! / −z_f − ω_pitch) · mass >> 6` (0x43cdc2..0x43ce4a). Only with `car+0x2570 >= 1` (contact).
//!
//! `z_mul` and the divisor `−z_f` are the SAME rear node; the fields stay separate to keep the
//! order of the truncations.

/// Inputs of the term. `z_mul` = `z_f` = `z(2770)` (rear node), `l` = `z(2768) − z(2770)`; the
/// divisor is `−z_f`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct YawInput {
    pub car_2570: i32,
    pub car_4ac: i32,
    /// Z component of the velocity in the body frame.
    pub v_long: i32,
    /// Y component of the local angular velocity.
    pub omega_pitch: i32,
    pub z_mul: i32,
    pub l: i32,
    pub z_f: i32,
    /// `car+0xc`.
    pub mass: i32,
}

/// `None` with `car+0x2570 < 1` or a null divisor.
pub fn yaw_term(e: &YawInput) -> Option<i32> {
    if e.car_2570 < 1 || e.l == 0 || e.z_f == 0 {
        return None;
    }
    let x = e.car_4ac.wrapping_mul(e.v_long) >> 12;
    let by_z = x.wrapping_mul(e.z_mul);
    let q = by_z.wrapping_div(e.l);
    let s = q.wrapping_shl(12);
    let r = s.wrapping_div(e.z_f.wrapping_neg());
    Some(r.wrapping_sub(e.omega_pitch).wrapping_mul(e.mass) >> 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> YawInput {
        YawInput {
            car_2570: 1,
            car_4ac: 4096,
            v_long: 1000,
            omega_pitch: 0,
            z_mul: 100,
            l: 200,
            z_f: 100,
            mass: 64,
        }
    }

    #[test]
    fn without_contact_or_null_divider_has_no_term() {
        assert_eq!(
            yaw_term(&YawInput {
                car_2570: 0,
                ..base()
            }),
            None
        );
        assert_eq!(yaw_term(&YawInput { l: 0, ..base() }), None);
        assert_eq!(yaw_term(&YawInput { z_f: 0, ..base() }), None);
    }

    #[test]
    fn operation_order() {
        // x=1000; 1000*100/200=500; 500<<12=2048000; /−100 = −20480; ·64>>6 = −20480.
        assert_eq!(yaw_term(&base()), Some(-20480));
        let e = YawInput {
            omega_pitch: 80,
            mass: 128,
            ..base()
        };
        assert_eq!(yaw_term(&e), Some((-20480 - 80) * 2));
    }

    #[test]
    fn null_speed_only_leaves_minus_omega() {
        let e = YawInput {
            v_long: 0,
            omega_pitch: 64,
            ..base()
        };
        assert_eq!(yaw_term(&e), Some(-64));
    }
}
