//! The repositioner (`0x4205c0`, the value of `DAT_009fe414`) and the `FUN_00421470` it calls.
//!
//! `CarDynamics` of each car calls it at the end (`0x474a02`), for every car of the table with
//! `+0x25e4` set ([`crate::race::Race`] `reposition_marked`). The 1st time (`+0x25e6 == 0`) it
//! looks for the node ([`next_node`]) and puts the car there with `FUN_00421470` ([`call_weights`],
//! [`node_orientation`], [`model_height`]).

use lm24_data::car_sim::CarState;

/// The loop of `FUN_004205c0` that advances `car+0x540` (index into the AI node table).
pub fn next_node(current_node: i32, n_nodes: i32, is_kind_2: impl Fn(i32) -> bool) -> i32 {
    let mut node = current_node;
    let mut found = false;
    let mut steps = 0;
    loop {
        if is_kind_2(node) {
            // Type 2 node: notes that it was found (and keeps advancing, like the original).
            found = true;
        } else if steps > 2 || found {
            // No type 2 after 3 steps, or already found: leaves.
            break;
        }
        steps += 1;
        node += 1;
        if n_nodes - 1 < node {
            node = 0;
        }
    }
    if !found {
        node = current_node;
    }
    node
}

/// The weights `(param_4, param_5)` of the two calls of `FUN_00421470` in `0x4205c0`
/// (`0x42066a..0x4206f7`).
pub fn call_weights(c21cc: u8) -> [(i32, i32); 2] {
    let a = (((u32::from(c21cc) * 2 + 1) << 24) as i32) >> 24;
    let b = i32::from((c21cc as i8).wrapping_mul(-2).wrapping_add(7));
    let first = (a, b);
    [first, if c21cc == 0xff { (4, 4) } else { first }]
}

/// The matrix `+0xa4..0xb4` of `FUN_00421470` (`0x4214f4..0x421574`) from the node angle (`+0x4e`).
pub fn node_orientation(angle: i16) -> [i16; 9] {
    let t = |i: i32| lm24_data::cos::sin_exact_q12((i & 0xfff) as usize);
    let a = i32::from(angle);
    let (s, c) = (t(a), t(a + 0x400));
    [s.wrapping_neg(), 0, c.wrapping_neg(), 0, 0x1000, 0, c, 0, s.wrapping_neg()]
}

/// `DAT_0049ac9c`: the divisor of the model height.
pub const HEIGHT_DIVIDER: i16 = 3;

/// The car's part of `+0x1c` (`FUN_00421470` `0x4219f5..`): `(short)((D+0xce − D+0xcc)·5)` divided
/// by that divisor.
pub fn model_height(cc: i16, ce: i16) -> i32 {
    let s = ce.wrapping_sub(cc).wrapping_mul(5);
    let (q, r) = (s / HEIGHT_DIVIDER, s % HEIGHT_DIVIDER);
    let v = (q as u16).wrapping_add((i32::from(r) >> 15) as u16) as i16;
    i32::from(v) * 0x40
}

/// The `CarState` fields that `FUN_00421470` writes (`0x4214d0..0x422dc5`), with the new position
/// and matrix.
pub fn restore_state_421470(car: &mut CarState, pos: [i32; 3], orient: [i16; 9]) {
    // `+0x18..20` and its copies `+0x3c`, `+0x48`, `+0x54`, `+0x60`; the matrix and its copies from
    // `+0xb8`.
    car.pos = pos;
    car.prev_pos = pos;
    car.orient = orient;
    car.previous_orient = orient;
    // `+0x30..38`, `+0x8c..94`, `+0x78..88`, `+0x518..520`.
    car.vel = [0; 3];
    car.ang_vel = [0; 3];
    car.engine_force = 0;
    car.lateral_torque = 0;
    car.collision_impulse = [0; 3];
    // `+0x4b0`, `+0x4b2`.
    car.field_4b0 = 0;
    car.field_4b2 = 0;
    // `+0x2520 = 1`, `+0x24f8`, `+0x2500`, `+0x25b4`, `+0x2560`.
    car.gear = 1;
    car.throttle = 0;
    car.brake = 0;
    car.steer = 0;
    car.car_2560 = 0;
    // `+0x2638`, `+0x2654`, `+0x262c`, `+0x538`, `+0x530`.
    car.speed_mag = 0;
    car.smooth_value = 0;
    car.ai_speed = 0;
    car.stopped = false;
    car.drag_wear_bias = 0;
    // `+0x524/528 = 0x7fff`.
    car.susp_limit = [0x7fff; 2];
    // `+0x25a4/25a8`, `+0x25ac/25b0`.
    car.wheel_angle_inc = [0; 2];
    car.wheel_angle = [0; 2];
    // `+0x20b4`, `+0x1e9d`, `+0x1e9e`, `+0x25e5`.
    car.extra = 0;
    car.tyre_worn = false;
    car.tyre_flat_edge = false;
    car.finished = false;
    // `+0x2600`, `+0x2598`, `+0x20a8`, `+0x20ac`, `+0x259c`.
    car.state = 0;
    car.car_2598 = 0;
    car.car_20a8 = 0;
    car.car_20ac = 0;
    car.car_259c = 0;
    // `+0x25d4`, `+0x550 = 5`.
    car.recovery_timer = 0;
    car.lod_550 = 5;
}

/// Another car, for the proximity test.
#[derive(Clone, Copy, Debug)]
pub struct OtherCar {
    pub pos: [i32; 3],
    /// `+0x25e4`, `+0x25e5`, `+0x512` and `+0x538` all == 0.
    pub free: bool,
    /// `car+0x253c`.
    pub v253c: i32,
}

/// Final part of `FUN_004205c0`: after incrementing `car+0x25dc` (`counter`), with `counter >
/// 0x1d`, the car is released if no other car is near.
pub fn proximity_test(
    counter: i32,
    pos: [i32; 3],
    limit: i32,
    other: &[OtherCar],
) -> bool {
    if counter <= 0x1d {
        return true;
    }
    other.iter().any(|o| {
        o.free && o.v253c <= limit && {
            let d = (0..3).fold(0i32, |s, i| {
                s.wrapping_add(o.pos[i].wrapping_sub(pos[i]).wrapping_abs())
            });
            d < 0xb900
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_node_already_kind_2() {
        assert_eq!(next_node(0, 10, |i| i == 0), 1);
    }

    #[test]
    fn kind_2_two_steps() {
        assert_eq!(next_node(5, 20, |i| i == 7), 8);
    }

    #[test]
    fn without_kind_2_lap_to_initial() {
        assert_eq!(next_node(5, 20, |_| false), 5);
    }

    #[test]
    fn lap_to_zero_to_pass_from_end() {
        assert_eq!(next_node(2, 3, |i| i == 0), 1);
        assert_eq!(next_node(1, 3, |i| i == 0), 1);
    }

    #[test]
    fn proximity() {
        let near = OtherCar {
            pos: [0x1000, 0, 0],
            free: true,
            v253c: 0,
        };
        let far = OtherCar {
            pos: [0xb900, 0, 0],
            free: true,
            v253c: 0,
        };
        assert!(!proximity_test(0x1e, [0; 3], 5, &[far]));
        assert!(proximity_test(0x1e, [0; 3], 5, &[far, near]));
        assert!(proximity_test(0x1d, [0; 3], 5, &[]));
        let occupied = OtherCar {
            free: false,
            ..near
        };
        assert!(!proximity_test(0x1e, [0; 3], 5, &[occupied]));
        let above = OtherCar { v253c: 6, ..near };
        assert!(!proximity_test(0x1e, [0; 3], 5, &[above]));
        let sum = OtherCar {
            pos: [0x4000, -0x4000, 0x3900],
            free: true,
            v253c: 0,
        };
        assert!(!proximity_test(0x1e, [0; 3], 5, &[sum]));
    }

    #[test]
    fn ai_weights_finish_in_center_and_from_player_repeat() {
        assert_eq!(call_weights(0xff), [(-1, 9), (4, 4)]);
        assert_eq!(call_weights(0), [(1, 7), (1, 7)]);
        assert_eq!(call_weights(3), [(7, 1), (7, 1)]);
    }

    #[test]
    fn matrix_of_in_looks_to_minus_cos_minus_sen() {
        // θ = 0: T(0) = 0, T(0x400) = 0x1000.
        assert_eq!(node_orientation(0), [0, 0, -0x1000, 0, 0x1000, 0, 0x1000, 0, 0]);
        // θ = 0x400: T(0x400) = 0x1000, T(0x800) = 0.
        assert_eq!(node_orientation(0x400), [-0x1000, 0, 0, 0, 0x1000, 0, 0, 0, -0x1000]);
    }

    #[test]
    fn lmcar02_model_height_is_248_u() {
        assert_eq!(model_height(-57, 92), 248 * 0x40);
        assert_eq!(model_height(1, 0), -2 * 0x40);
    }

    #[test]
    fn restore_zeros_dynamics_and_guard_fuel() {
        let mut c = CarState::at_rest();
        c.vel = [5; 3];
        c.engine_temp = 1234;
        c.recovery_timer = 200;
        c.gear = 4;
        restore_state_421470(&mut c, [1, 2, 3], node_orientation(0));
        assert_eq!((c.pos, c.prev_pos, c.vel, c.gear), ([1, 2, 3], [1, 2, 3], [0; 3], 1));
        assert_eq!((c.engine_temp, c.recovery_timer, c.susp_limit), (1234, 0, [0x7fff; 2]));
    }
}
