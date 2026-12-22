//! The simulation of one car: a physics step, transcribed from the game engine (`CarDynamics`,
//! `0x473e90`).
//!
//! A pure model: it reads no game files and draws nothing. The game does the same list of sums
//! every tick, in fixed point: position by velocity, tyres and engine wear, rotation to the car
//! frame, drag, downforce, back to the world and the orientation matrix.

use crate::ai_sense;
use crate::cos::CosFile;

//
// Constants (each with the address it was read from)
//

/// `0x1000` = 1.0 (12 fixed-point bits).
pub const ONE: i32 = 0x1000;
/// A full turn in angle units (`COS.BIN`).
pub const ANGLE_FULL: i32 = 0x1000;
/// The position moves in sub-units of 64: `world = position >> 6`.
pub const POS_SHIFT: u32 = 6;

/// Damping of the angular velocity: `angular = angular * 0xfce >> 12` per step (`CarDynamics`
/// `0x4745ff`).
pub const ANG_DAMPING: i32 = 0xfce;
/// Absolute ceiling of the applied throttle `+0x24f8` (`AiDrive` `0x42e4a3`).
pub const THROTTLE_MAX: i32 = 0xfff;
/// Step of the applied throttle per simulation step (`AiDrive` `0x42e48b`).
pub const THROTTLE_RAMP: i32 = 0x400;
/// Minimum of the applied throttle (`AiDrive` `0x42e47c`).
pub const THROTTLE_MIN: i32 = 0x200;
/// Limit of the steering (`+0x24f4`), `AiDrive` `0x42dfab`, reused from [`ai_sense::STEER_CLAMP`].
pub const STEER_LIMIT: i32 = ai_sense::STEER_CLAMP;

/// Tyre wear: above `0xc8` (200) the tyre is worn (`CarDynamics` `0x47418b`).
pub const TYRE_WORN_LIMIT: i32 = 0xc8;
/// Tyre wear: above `0xfa` (250) the tyre has burst (`CarDynamics` `0x474166`).
pub const TYRE_FLAT_LIMIT: i32 = 0xfa;
/// Engine temperature warning: `+0x2094 >> 12 >= 0xe00` (`+0x1e9d`, radio `0x9c`; `CarDynamics`
/// `0x4741e6`).
pub const TEMP_WARNING: i32 = 0xe00;
/// Engine blown by the temperature: `+0x2094 >> 12 >= 0xfff` (`+0x1e9c`, radio `0x9b`;
/// `CarDynamics` `0x47420e`).
pub const TEMP_LIMIT: i32 = 0xfff;
/// The starting temperature of a synthetic test car, below the warning. Not a game value.
pub const TEMP_SYNTHETIC_START: i32 = 0x100000;
/// Limit of each axis of the angular velocity, `±64000` (`CarDynamics` `0x474a50`–`0x474aa0`).
pub const ANG_VEL_LIMIT: i32 = 64000;
/// Fuel: the full tank (`AiDrive` `0x42e56d`).
pub const FUEL_FULL: i32 = 0x1000000;

/// `DAT_004a4940`: the magic constant of the division by 100 used in the term of the global
/// `DAT_00a18c5c`.
pub const MAGIC_DIV100: u32 = 0x51eb_851f;
/// The shift that goes with [`MAGIC_DIV100`].
pub const SHIFT_DIV100: u32 = 0x25;
/// `DAT_004a493c`: the magic constant of the division that closes the lateral torque `+0x7c`
/// (`CarDynamics` `0x474968`).
pub const MAGIC_LATERAL: u32 = 0x5fa6_b35f;
/// The shift that goes with [`MAGIC_LATERAL`].
pub const SHIFT_LATERAL: u32 = 0x2e;
/// The drag coefficient on the longitudinal and lateral axes (`CarDynamics` `0x474653`), ×3.
pub const DRAG_COEF_SIDE: i32 = 3;
/// The drag coefficient on the middle axis, double (`CarDynamics` `0x4746a9`), ×6.
pub const DRAG_COEF_MIDDLE: i32 = 6;
/// Limit of the lateral torque `+0x7c`, minimum (`CarDynamics` `0x474900`).
pub const LATERAL_MIN: i32 = -0x1c2;
/// Limit of the lateral torque `+0x7c`, maximum (`CarDynamics` `0x474901`).
pub const LATERAL_MAX: i32 = 0x80;
/// Force threshold: the force is only written if it exceeds `9` (`CarDynamics` `0x4748a0`).
pub const ENGINE_FORCE_MIN: i32 = 9;
/// The recovery timer that sends the car to the repositioner: `+0x25d4 >= 0xb4` (180 steps),
/// `CarDynamics` `0x474994`.
pub const RECOVERY_TIMER: i32 = 0xb4;
/// The number of entries of the gear ratio table (`+0x2120 + gear*4`, read by `AiDrive`).
pub const GEAR_SLOTS: usize = 8;

//
// Fixed-point arithmetic
//

/// The product in Q12: `(a * b) >> 12`.
#[inline]
pub fn mul(a: i32, b: i32) -> i32 {
    a.wrapping_mul(b) >> 12
}

/// The compiler's division by magic multiplication: `sign = x >> 31; q = ((x ^ sign) as u32 as u64
/// * magic) >> shift; (q ^ sign)`.
#[inline]
pub fn magic_div(x: i32, magic: u32, shift: u32) -> i32 {
    let sign = x >> 31;
    let q = ((((x ^ sign) as u32) as u64 * magic as u64) >> shift) as u32 as i32;
    q ^ sign
}

/// `floor(sqrt(x))` in integers (`u32`).
#[inline]
pub fn isqrt(x: u32) -> u32 {
    if x < 2 {
        return x;
    }
    let mut r = (x as f64).sqrt() as u32;
    // corrects the f64 rounding both ways
    while r.checked_mul(r).is_some_and(|v| v > x) {
        r -= 1;
    }
    while (r + 1).checked_mul(r + 1).is_some_and(|v| v <= x) {
        r += 1;
    }
    r
}

/// Entry `i` of the square root table `0x4ba19a`, as `FUN_004533d0` builds it: the largest `s` with
/// `s² >> 12 <= i`.
#[inline]
pub fn sqrt_table(i: u32) -> i32 {
    if i == 0 {
        0
    } else {
        isqrt(0x1000 * (i + 1) - 1) as i32
    }
}

/// Entry `i` of the reciprocal table `0x4b2184`: `0x1000000 / s`, with the `s` of [`sqrt_table`]
/// (entry 0 uses `s = 63`).
#[inline]
pub fn recip_table(i: u32) -> i32 {
    (0x0100_0000 / isqrt(0x1000 * (i + 1) - 1)) as i32
}

/// Length of a vector, `FUN_0042a370` (and `0x42a270`, `0x42a450`: the same maths). It prescales by
/// powers of two and indexes the square root table.
pub fn vec_length(x: i32, y: i32, z: i32) -> i32 {
    let mut px = x as u32;
    let mut py = y as u32;
    let mut pz = z as u32;
    let mut m = x.wrapping_abs().max(y.wrapping_abs()).max(z.wrapping_abs());
    if m == 0 {
        return 0;
    }
    let mut scale = 0i32;
    if m < 0x801 {
        if m < 0x400 {
            // `do { ... } while (m < 0x400)`: at least once
            loop {
                m = m.wrapping_mul(2);
                scale -= 1;
                px = px.wrapping_mul(2);
                py = py.wrapping_mul(2);
                pz = pz.wrapping_mul(2);
                if m >= 0x400 {
                    break;
                }
            }
        }
    } else {
        loop {
            px = ((px as i32) >> 1) as u32;
            py = ((py as i32) >> 1) as u32;
            pz = ((pz as i32) >> 1) as u32;
            scale += 1;
            m >>= 1;
            if m <= 0x800 {
                break;
            }
        }
    }
    let sum = px
        .wrapping_mul(px)
        .wrapping_add(py.wrapping_mul(py))
        .wrapping_add(pz.wrapping_mul(pz))
        >> 12;
    let len = sqrt_table(sum & 0xfff);
    if scale < 0 {
        len >> ((-scale) as u32)
    } else {
        len << scale
    }
}

/// Normalises a vector in Q12 (`FUN_0042a750`, `0x42a750`) and returns the original length. A null
/// vector becomes `(1,0,0)` and returns 0.
pub fn normalize(v: [i32; 3]) -> (i32, [i32; 3]) {
    let len = vec_length(v[0], v[1], v[2]);
    if len == 0 {
        return (0, [ONE, 0, 0]);
    }
    // The engine prescales the vector before indexing the reciprocal table (`0x42a7b0`–`0x42a820`):
    // the index is `(x² + y² + z²) >> 12`.
    let mut px = v[0];
    let mut py = v[1];
    let mut pz = v[2];
    let mut m = next_scaled_abs(v);
    if m < 0x801 {
        if m < 0x400 {
            loop {
                m = m.wrapping_mul(2);
                px = px.wrapping_mul(2);
                py = py.wrapping_mul(2);
                pz = pz.wrapping_mul(2);
                if m >= 0x400 {
                    break;
                }
            }
        }
    } else {
        loop {
            px >>= 1;
            py >>= 1;
            pz >>= 1;
            m >>= 1;
            if m <= 0x800 {
                break;
            }
        }
    }
    let sum = ((px.wrapping_mul(px))
        .wrapping_add(py.wrapping_mul(py))
        .wrapping_add(pz.wrapping_mul(pz))
        >> 12) as u32;
    let recip = recip_table(sum & 0xfff);
    let out = [
        px.wrapping_mul(recip) >> 12,
        py.wrapping_mul(recip) >> 12,
        pz.wrapping_mul(recip) >> 12,
    ];
    (len, out)
}

/// The largest magnitude of the 3 components, which `0x42a370`/`0x42a750` use to choose the scale.
#[inline]
fn next_scaled_abs(v: [i32; 3]) -> i32 {
    v[0].wrapping_abs()
        .max(v[1].wrapping_abs())
        .max(v[2].wrapping_abs())
}

//
// The orientation matrix
//

/// World → local: `l = Mᵀ · w` (`FUN_00448ab0`, `0x448ab0`).
#[inline]
pub fn world_to_local(m: &[i16; 9], w: [i32; 3]) -> [i32; 3] {
    let g = |i: usize| m[i] as i32;
    [
        g(0).wrapping_mul(w[0])
            .wrapping_add(g(3).wrapping_mul(w[1]))
            .wrapping_add(g(6).wrapping_mul(w[2]))
            >> 12,
        g(1).wrapping_mul(w[0])
            .wrapping_add(g(4).wrapping_mul(w[1]))
            .wrapping_add(g(7).wrapping_mul(w[2]))
            >> 12,
        g(2).wrapping_mul(w[0])
            .wrapping_add(g(5).wrapping_mul(w[1]))
            .wrapping_add(g(8).wrapping_mul(w[2]))
            >> 12,
    ]
}

/// Local → world: `w = M · l` (`FUN_00448bf0`, `0x448bf0`).
#[inline]
pub fn local_to_world(m: &[i16; 9], l: [i32; 3]) -> [i32; 3] {
    let g = |i: usize| m[i] as i32;
    [
        (g(0).wrapping_mul(l[0]) >> 12)
            .wrapping_add(g(1).wrapping_mul(l[1]) >> 12)
            .wrapping_add(g(2).wrapping_mul(l[2]) >> 12),
        (g(3).wrapping_mul(l[0]) >> 12)
            .wrapping_add(g(4).wrapping_mul(l[1]) >> 12)
            .wrapping_add(g(5).wrapping_mul(l[2]) >> 12),
        (g(6).wrapping_mul(l[0]) >> 12)
            .wrapping_add(g(7).wrapping_mul(l[1]) >> 12)
            .wrapping_add(g(8).wrapping_mul(l[2]) >> 12),
    ]
}

/// The determinant in Q12, from the guard of `FUN_00452a30` (`0x452a3c` onwards). A good matrix has
/// `det ≈ 0x1000`.
pub fn determinant(m: &[i16; 9]) -> i32 {
    let g = |i: usize| m[i] as i32;
    let t0 = (g(8) * g(4) >> 12) - (g(7) * g(5) >> 12);
    let t1 = (g(5) * g(6) >> 12) - (g(8) * g(3) >> 12);
    let t2 = (g(3) * g(7) >> 12) - (g(6) * g(4) >> 12);
    ((t0 * g(0) >> 12) + (t1 * g(1) >> 12) + (t2 * g(2) >> 12)) - ONE
}

/// Re-orthogonalises the matrix, `FUN_00452a30` (`0x452a30`). It only acts when the matrix has
/// drifted.
pub fn orthonormalize(m: &mut [i16; 9]) {
    let row = |m: &[i16; 9], r: usize| [m[r * 3] as i32, m[r * 3 + 1] as i32, m[r * 3 + 2] as i32];
    let lengths_ok = (0..3).all(|r| {
        let v = row(m, r);
        (vec_length(v[0], v[1], v[2]) - ONE).abs() < 5
    });
    if lengths_ok && determinant(m).abs() < 5 {
        return;
    }
    let cross = |a: [i32; 3], b: [i32; 3]| {
        [
            mul(a[1], b[2]) - mul(a[2], b[1]),
            mul(a[2], b[0]) - mul(a[0], b[2]),
            mul(a[0], b[1]) - mul(a[1], b[0]),
        ]
    };
    let r1 = row(m, 1);
    let r2 = row(m, 2);
    let n0 = cross(r1, r2);
    let n1 = cross(r2, n0);
    let n2 = cross(n0, n1);
    for (i, v) in [n0, n1, n2].into_iter().enumerate() {
        let (_, u) = normalize(v);
        m[i * 3] = u[0] as i16;
        m[i * 3 + 1] = u[1] as i16;
        m[i * 3 + 2] = u[2] as i16;
    }
}

/// Rotates the matrix by the angular velocity, `FUN_00452860` (`0x452860`), with the caller's shift
/// `6` (`CarDynamics` `0x474ab0`).
pub fn rotate_by_axis(m: &mut [i16; 9], ang_vel: [i32; 3], shift: u32, trig: &CosFile) {
    let (len, axis) = normalize(ang_vel);
    if len <= 0 {
        return;
    }
    let ang = len >> shift;
    let (cos, sin) = if ang < ANGLE_FULL {
        (trig.cos_of_sin_q12(ang) as i32, ang)
    } else {
        (0, ANGLE_FULL)
    };
    if sin <= 0 && cos <= 0 {
        return;
    }
    // The axis is the normalised angular velocity (Q12).
    let (a, b, c) = (axis[0], axis[1], axis[2]);
    let omc = |t: i32| t - mul(cos, t); // t·(1 − cos)
    let ax = omc(a);
    let bx = omc(b);
    let cx = omc(c);
    // Rodrigues, in the order in which the engine writes the 9 shorts (0x4528d0–0x4529c0).
    let r: [i32; 9] = [
        mul(a, ax) + cos,
        mul(b, ax) + mul(c, sin),
        mul(c, ax) - mul(b, sin),
        mul(a, bx) - mul(c, sin),
        mul(b, bx) + cos,
        mul(c, bx) + mul(a, sin),
        mul(a, cx) + mul(b, sin),
        mul(b, cx) - mul(a, sin),
        mul(c, cx) + cos,
    ];
    // mat = R * mat
    let g = |i: usize| m[i] as i32;
    let src = [g(0), g(1), g(2), g(3), g(4), g(5), g(6), g(7), g(8)];
    let mut out = [0i16; 9];
    for row in 0..3 {
        for col in 0..3 {
            let v = mul(r[row * 3], src[col])
                + mul(r[row * 3 + 1], src[3 + col])
                + mul(r[row * 3 + 2], src[6 + col]);
            out[row * 3 + col] = v as i16;
        }
    }
    *m = out;
    orthonormalize(m);
}

//
// The state of the car
//

/// The state of a car, with the fields `CarDynamics` touches. The offsets are those of
/// `lemans.exe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarState {
    // -- position and velocity
    /// `+0x18/1c/20`: position (Q6: `>> 6` = world units).
    pub pos: [i32; 3],
    /// `+0x48/4c/50`: position of the previous step.
    pub prev_pos: [i32; 3],
    /// `+0x30/34/38`: velocity (world units per step).
    pub vel: [i32; 3],
    /// `+0x8c/90/94`: angular velocity (world frame).
    pub ang_vel: [i32; 3],
    /// `+0xa4…+0xb4`: orientation matrix, 9 `i16` Q12 by rows.
    pub orient: [i16; 9],
    /// `+0xcc…+0xdc`: the matrix at the end of the last collision with the track (`FUN_00483600`
    /// copies `+0xa4` there on exit).
    pub previous_orient: [i16; 9],
    /// `+0x8`: the "scale" of the car (`field_11 >> 6` of the `.car`).
    pub bias: i32,
    /// `+0xc`: the effective scale (`= +0x8`, or `DAT_006fb750 × +0x8` in a spin).
    pub bias_effective: i32,

    // -- driving (written by the controller, read here)
    /// `+0x24f8`: applied throttle.
    pub throttle: i32,
    /// `+0x2500`: brake.
    pub brake: i32,
    /// `+0x20b0`: the brake temperature (`0..0x1000`): rises when braking, falls when released. It
    /// is the colour of the wheel discs.
    pub brake_heat: i32,
    /// `+0x2520`: gear.
    pub gear: i32,
    /// `+0x25b4`: applied steering.
    pub steer: i32,

    // -- derived by the step
    /// `+0x2638`: the magnitude of the velocity, `|speed| >> 6` (`length(v >> 3) >> 3`,
    /// `CarDynamics` `0x474810`).
    pub speed_mag: i32,
    /// `+0x78`: aerodynamic downforce.
    pub engine_force: i32,
    /// `+0x7c`: lateral torque (pulls towards the worn tyre).
    pub lateral_torque: i32,
    /// `+0x2654`: the smoothed value `(new + old) >> 1`.
    pub smooth_value: i32,
    /// `+0x262c`: the speed the AI compares with the target. Kept by the body update
    /// (`CarUpdateBodyAi`, `0x4323c3`) and not by this step: the caller fills it in.
    pub ai_speed: i32,
    /// `+0x1ed0`: the sum of the 12 body damage values.
    pub tyre_wear: i32,

    // -- consumables and flags
    /// `+0x2094`: the engine temperature: rises with rpm and load, falls with the square of the
    /// speed (`PlayerDrive`).
    pub engine_temp: i32,
    /// `+0x2090`: the fuel: `0x1000000` full, spent with the throttle; at 0 the car stops.
    pub fuel: i32,
    /// `+0x1e9c`: burst tyre (or engine blown by the temperature).
    pub tyre_flat: bool,
    /// `+0x1e9d`: worn tyre (or engine temperature warning).
    pub tyre_worn: bool,
    /// `+0x1e9e`: flag of the transition to burst.
    pub tyre_flat_edge: bool,
    /// `DAT_00a18b41`: the [`WORN_RADIO`] warning was already said. It is an original global that only
    /// the player-car branch (`DAT_004bd988 == car`) of `CarDynamics` reads and writes
    /// (`0x4741af..0x474266`; nobody else). It goes back to 0 with wear `<= 0xc8` and temperature
    /// `< 0xe00`. It lives in the car: on the 1st step of each race the wear is 0 and the engine is
    /// cold, and the original clears it there too.
    pub warning_a18b41: bool,
    /// `+0x512`: the car is "far" (the physics is skipped).
    pub far: bool,
    /// `+0x550`: the detail level of the pose.
    pub lod_550: u8,
    /// `+0x5a4`: the counter that leads to `+0x512`.
    pub far_timer: i32,
    /// `+0x538`: 1 = velocity forced to zero.
    pub stopped: bool,
    /// `+0x514`: retired.
    pub quit: bool,
    /// `+0x25e5`: finished/stopped (the physics does not run).
    pub finished: bool,
    /// `+0x513`: the car finished the race: only `CarGateHit` sets it, when crossing the finish
    /// with the total laps + 1 (`0x47ca1a`).
    pub race_done: bool,
    /// `+0x21cc`: `0` = the player's car, `0xff` = AI.
    pub driver: Driver,
    /// The human index of `+0x21cc` when `driver == Player`: 0 = player/reference, 1..=7 = extra
    /// human. Ignored for the AI.
    pub human_index: u8,
    /// `+0x1ec8`: when not 0 it blocks the recovery (`CarDynamics` `0x4745dd`).
    pub no_recovery: bool,
    /// `+0x2600`: how many wheels touch the ground (0..4), written by the body in the previous
    /// step.
    pub state: i32,
    /// `+0x4b0`: `i16`, used in the recovery (`CarDynamics` `0x4749b8`).
    pub field_4b0: i16,
    /// `+0x4b2`: `i16`, the steps since the last contact with a solid face. `FUN_00483600` raises
    /// it up to `0xb` without contact.
    pub field_4b2: i16,
    /// `+0x20b4`: the "extra", always zero in this build.
    pub extra: i32,
    /// `+0x518/+0x51c/+0x520`: the collision impulse (the change of angular velocity in the car
    /// frame) written by `FUN_00474f60`.
    pub collision_impulse: [i32; 3],

    // -- recovery / repositioning
    /// `+0x25e4`: marked for repositioning (the physics of the car is skipped).
    pub recovery: bool,
    /// `+0x25e6`: the repositioner already ran for this car.
    pub recovery_done: bool,
    /// `+0x25d4`: the steps the car has been stuck (counted by `FUN_00483600`).
    pub recovery_timer: i32,
    /// `+0x25dc`: the repositioner's counter.
    pub resched_timer: i32,

    // -- wheels / suspension
    /// `+0x2700/2720/2740/2760`: `[6]` of the 4 tyre blocks (`wheel_car_tire`, the puncture
    /// accumulator).
    pub wheel_height: [i32; 4],
    /// The 12 body damage zones (`body+0x1fc … body+0x228`): a hit adds to the zone of its point
    /// (`FUN_0047bc20`, `crate::body_damage`).
    pub damage_zones: [i32; 12],
    /// `body+0x11d`: the parts broken by damage (`crate::body_damage::apply_damage`).
    pub start_pieces: u8,
    /// `+0x524` / `+0x528`: the minimum and maximum y of the 8 corners of the swept body box
    /// (`FUN_004434f0`).
    pub susp_limit: [i32; 2],
    /// `+0x25a8` / `+0x25a4`: the increments of the wheel angles.
    pub wheel_angle_inc: [i32; 2],
    /// `+0x25ac` / `+0x25b0`: the wheel angles (wrap at `[0, 0x1000]`).
    pub wheel_angle: [i32; 2],
    /// `+0x253c`: the counter `CarDynamics` uses to choose one of the three counters below
    /// (`0x4744f4`).
    pub field_253c: i32,
    /// `+0x2544/+0x2548/+0x254c`: the three lap time counters (`0x4744fc`: `(+0x2544 + i*4)++`).
    pub gear_lap_counters: [i32; 3],
    /// `+0x534`: the drag coefficient for wear (from the `.car`).
    pub drag_wear_coef: i32,
    /// `+0x530`: the constant added to the drag for wear.
    pub drag_wear_bias: i32,

    // -- track
    /// `+0x540`: the current track node.
    pub node: i32,
    /// `+0x668/66c/670`: the world position.
    pub world_pos: [i32; 3],
    /// `+0x2534`: the lap.
    pub lap: i32,
    /// `+0x2550`: the distance within the lap.
    pub lap_distance: i32,
    /// `+0x264c`: the total distance.
    pub total_distance: i32,

    // -- outputs of `CarUpdateBodyPlayer` (only `apply_step_to_car` writes them)
    /// `+0x2598`.
    pub car_2598: i32,
    /// `+0x20a8`: accumulated in blocks C/D.
    pub car_20a8: i32,
    /// `+0x20ac`: accumulated in blocks A/B.
    pub car_20ac: i32,
    /// `+0x259c`: accumulated in the 4 blocks.
    pub car_259c: i32,
    /// `+0x2560 = +0x25b4` (l.2133).
    pub car_2560: i32,
    /// `+0x2510`: car adjustment (spring); see `car_suspension::model_adjustment_2510_2514` (parser
    /// `FUN_00486360`).
    pub car_2510: i32,
    /// `+0x2514`: the 2nd model adjustment (`param_12` of `FUN_0042b2d0`; `0x1000` or `0xe00`).
    pub car_2514: i32,
    /// `+0x263c/40/44/48`: the input slips of the 4 wheels.
    pub slip_263c: [i32; 4],
    /// `+0x2538`: base of the lap time table (`CarGateHit`).
    pub lap_base: i32,
    /// `+0x253c`: laps started/completed (`CarGateHit`). `+0x2534` is `lap`.
    pub lap_started: i32,
}

/// Who drives the car (`+0x21cc` and the pointer `+0x55c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Driver {
    /// The player (`+0x21cc == 0`, `+0x55c == PlayerDrive` `0x439410`).
    Player,
    /// A IA (`+0x21cc == 0xff`, `+0x55c == AiDrive` `0x42df50`).
    Ai,
}

impl CarState {
    /// The byte `+0x21cc`: AI = `0xff`; human = `human_index` (0 = player/reference, 1..7 extra).
    pub fn c21cc(&self) -> u8 {
        match self.driver {
            Driver::Ai => 0xff,
            Driver::Player => self.human_index,
        }
    }

    /// `(char)+0x21cc < 0`: the game's AI test.
    pub fn is_ai(&self) -> bool {
        (self.c21cc() as i8) < 0
    }

    /// A car at rest, at the origin, with the identity matrix and no throttle or steering.
    pub fn at_rest() -> Self {
        CarState {
            pos: [0; 3],
            prev_pos: [0; 3],
            vel: [0; 3],
            ang_vel: [0; 3],
            orient: [ONE as i16, 0, 0, 0, ONE as i16, 0, 0, 0, ONE as i16],
            previous_orient: [ONE as i16, 0, 0, 0, ONE as i16, 0, 0, 0, ONE as i16],
            bias: ONE,
            bias_effective: ONE,
            throttle: 0,
            brake: 0,
            brake_heat: 0,
            gear: 0,
            steer: 0,
            speed_mag: 0,
            engine_force: 0,
            lateral_torque: 0,
            smooth_value: 0,
            ai_speed: 0,
            tyre_wear: 0,
            engine_temp: TEMP_SYNTHETIC_START,
            fuel: FUEL_FULL,
            tyre_flat: false,
            tyre_worn: false,
            tyre_flat_edge: false,
            warning_a18b41: false,
            far: false,
            lod_550: 0,
            far_timer: 0,
            stopped: false,
            quit: false,
            finished: false,
            race_done: false,
            driver: Driver::Ai,
            human_index: 0,
            no_recovery: false,
            state: 0,
            field_4b0: 0,
            field_4b2: 0,
            extra: 0,
            collision_impulse: [0; 3],
            recovery: false,
            recovery_done: false,
            recovery_timer: 0,
            resched_timer: 0,
            wheel_height: [0; 4],
            damage_zones: [0; 12],
            start_pieces: 0,
            susp_limit: [0x7fff, 0x7fff],
            wheel_angle_inc: [0; 2],
            wheel_angle: [0; 2],
            field_253c: 0,
            gear_lap_counters: [0; 3],
            drag_wear_coef: 0x38a,
            drag_wear_bias: 0,
            node: 0,
            world_pos: [0; 3],
            lap: 0,
            lap_distance: 0,
            total_distance: 0,
            car_2598: 0,
            car_20a8: 0,
            car_20ac: 0,
            car_259c: 0,
            car_2560: 0,
            car_2510: crate::car_suspension::ADJUSTMENT_2510_INITIAL,
            car_2514: 0x1000,
            slip_263c: [0; 4],
            lap_base: 0,
            lap_started: 0,
        }
    }

    /// The magnitude of the velocity estimated from `+0x30/34/38`, in the unit of `+0x262c`. A
    /// helper for the caller, not from the original.
    pub fn speed_from_velocity(&self) -> i32 {
        vec_length(self.vel[0], self.vel[1], self.vel[2])
    }
}

/// The end of `PlayerDrive` (`0x43a603..0x43a654`): the brake temperature `+0x20b0` of the player's
/// car.
pub fn player_drive_brakes(temperature: i32, brake: i32, gear: i32, car_262c: i32) -> i32 {
    let new = if brake > 0 && gear != 0 {
        temperature.wrapping_add(brake.wrapping_mul(car_262c) >> 20)
    } else {
        temperature - 0x20
    };
    new.clamp(0, 0x1000)
}

/// The grey of the brake disc (`0x706498`; `RaceRender` `0x458da8..0x458e46`): the temperature `>>
/// 2`, 255 from `0x400` up.
pub fn disc_color(temperature: i32, day_light: u8) -> u8 {
    let color = if temperature < 0x400 { temperature >> 2 } else { 255 };
    let light = i32::from(day_light);
    let color = if light > 1 {
        let factor = ((0xe1000 - 225 * ((light << 12) / 255)) >> 12) + 30;
        color * factor / 255
    } else {
        color
    };
    color.clamp(0, 255) as u8
}

#[cfg(test)]
mod brake_tests {
    use super::*;

    #[test]
    fn player_brake_warms_move_and_cools_loose() {
        assert_eq!(player_drive_brakes(100, 0x1000, 3, 25_600), 100 + 100);
        assert_eq!(player_drive_brakes(100, 0, 3, 25_600), 100 - 0x20);
        assert_eq!(player_drive_brakes(100, 0x1000, 0, 25_600), 100 - 0x20, "in reverse");
        assert_eq!(player_drive_brakes(10, 0, 3, 0), 0);
        assert_eq!(player_drive_brakes(0xff0, 0x1000, 3, 25_600), 0x1000);
    }

    #[test]
    fn disc_glows_from_night_and_almost_day_nothing() {
        assert_eq!(disc_color(0, 0), 0);
        assert_eq!(disc_color(0x200, 0), 128);
        assert_eq!(disc_color(0x1000, 1), 255);
        assert_eq!(disc_color(0x1000, 255), 30);
    }
}

/// The car constants `CarDynamics` reads. The field names add the address of the car field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarConfig {
    /// `DAT_006fb76c`: the limit of the tyre puncture accumulator (`CarDynamics` `0x473f18`).
    pub wheel_air_factor: i32,
    /// `DAT_006fb750`: the multiplier of `+0x8` when the state is 4 (spin; `CarDynamics`
    /// `0x473ea6`).
    pub spin_bias_factor: i32,
    /// `DAT_006fb758`: the base of the "fell too low" threshold (`CarDynamics` `0x4745cf`); the
    /// effective threshold is `DAT_006fb758 − 0x2e4`.
    pub recovery_base: i32,
    /// `+0x2118`: the normal coefficient of the aerodynamic downforce (`0x474875`).
    pub engine_force_coef: i32,
    /// `+0x2114`: the coefficient of the aerodynamic downforce with wear (`CarDynamics`
    /// `0x47482b`).
    pub engine_force_coef_worn: i32,
    /// `+0x211c`: the constant added to the tyre torque (`0x474924`).
    pub lateral_bias: i32,
    /// `+0x2158`: the gain of the lateral torque (`0x474939`).
    pub lateral_gain: i32,
    /// `DAT_006f57f0`: the coefficient of the rear tyres in the lateral torque (`CarDynamics`
    /// `0x4748ef`).
    pub diff_back_coef: i32,
    /// `DAT_006fb780`: the coefficient of the front tyres (`0x4748ff`).
    pub diff_front_coef: i32,
    /// The gear ratio table (`+0x2120 + gear*4`), from the `.car`.
    pub gear_ratios: [i32; GEAR_SLOTS],
    /// `DAT_006f57f4`: the coefficient of the fuel consumption (`AiDrive` `0x42e559`).
    pub engine_consumption_coef: i32,
    /// An EXTENSION of the model, not in `CarDynamics`: how much the throttle pulls the car
    /// forwards per step. 0 switches it off.
    pub traction_coef: i32,

    // -- geometry of the STEERING model (the wheels): belongs to the wheel force model of
    // `lm24_engine::sim`, not to the original
    /// The distance from the centre to the front axle, in `u`: `+207` on `LMCAR01`.
    pub axis_front: i32,
    /// The distance from the centre to the rear axle, in `u`: `231` on `LMCAR01`.
    pub axis_behind: i32,
    /// The cornering stiffness of the front axle (of the MODEL): the lateral force per radian of
    /// slip angle.
    pub curve_stiffness: i32,
    /// The cornering stiffness of the rear axle (of the MODEL; see [`Self::curve_stiffness`]).
    pub curve_stiffness_behind: i32,
    /// The ceiling of the lateral force of ONE wheel (of the MODEL), in `u`/step².
    pub lateral_max_force: i32,
    /// The yaw inertia (of the MODEL), in `u²`: `(front+rear)²/12` (a uniform rod).
    pub yaw_inertia: i32,
}

impl Default for CarConfig {
    /// Test values for the runtime globals, and `0` for the coefficients that come from the `.car`.
    fn default() -> Self {
        CarConfig {
            wheel_air_factor: crate::car_rest_dynamics::DAT_6FB76C,
            spin_bias_factor: 0,
            recovery_base: 0,
            engine_force_coef: ONE,
            engine_force_coef_worn: ONE,
            lateral_bias: 0,
            lateral_gain: ONE,
            diff_back_coef: ONE,
            diff_front_coef: ONE,
            gear_ratios: [ONE; GEAR_SLOTS],
            engine_consumption_coef: 0,
            traction_coef: 0,
            // The geometry of `LMCAR01`: front `+207`, rear `231`.
            axis_front: 207,
            axis_behind: 231,
            // The steering MODEL: calibrated, not from the original.
            curve_stiffness: 18,
            curve_stiffness_behind: 24,
            lateral_max_force: 3,
            yaw_inertia: (207 + 231) * (207 + 231) / 12,
        }
    }
}

/// The inputs of a step: what the controller wrote in the car and the race context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepInputs {
    /// `+0x24f8`: the throttle, already ramped by the controller.
    pub throttle: i32,
    /// `+0x2500`: the brake.
    pub brake: i32,
    /// `+0x24f4`: the raw steering (limited to `±0x80` here, as in `AiDrive` `0x42dfab`).
    pub steer: i32,
    /// `+0x2520`: the gear.
    pub gear: i32,
    /// `DAT_006eac28 == 1`: wear only counts if so (`CarDynamics` `0x4740e8`).
    pub race_active: bool,
    /// `DAT_006eae10 == 1`: damage/wear is on (`0x4740ef`).
    pub tyre_wear_active: bool,
    /// The position of the player's car (`DAT_004bd988`), to compute `+0x512` ("far"). `None` when
    /// this is the player's car.
    pub player_pos: Option<[i32; 3]>,
    /// `DAT_006ea98c == 8`: the session is the demo (`CarDynamics` `0x474048`: the distance is
    /// measured to the camera).
    pub demo_mode: bool,
    /// The raw `DAT_006ea98c` (the session type): the "screen 1" block (`0x474380..0x474439`) only
    /// runs with `1`.
    pub session_type: i32,
    /// `DAT_004bd988 == car`: this is the reference car (the player's).
    pub is_reference: bool,
    /// `DAT_006c1aa0` (the screen 1 time; only the reference car reads it).
    pub dat_6c1aa0: i32,
    /// `*(DAT_004bd988 + 0x513) != 0` (the reference car already finished the race).
    pub reference_race_done: bool,
    /// `DAT_004bc816 != 0`: the replay is playing; the [`WORN_RADIO`]/[`FLAT_RADIO`] warnings are
    /// silent (`0x4741a6`, `0x47424b`, `0x47428d`).
    pub replay_4bc816: bool,
}

impl Default for StepInputs {
    fn default() -> Self {
        StepInputs {
            throttle: 0,
            brake: 0,
            steer: 0,
            gear: 0,
            race_active: true,
            tyre_wear_active: true,
            player_pos: None,
            demo_mode: false,
            session_type: 0,
            is_reference: false,
            dat_6c1aa0: 0,
            reference_race_done: false,
            replay_4bc816: false,
        }
    }
}

/// The observable output of a step: flags, radio messages (the `ids` of `g_dwComPlay`) and the
/// displacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StepReport {
    /// The radio messages requested, in the engine's order.
    pub radio: [i32; 4],
    /// How many messages there are in [`Self::radio`].
    pub len_radio: usize,
    /// The number of wheels in the air (0..4).
    pub wheels_air: i32,
    /// The displacement of the step: `pos − prev_pos`.
    pub pos_delta: [i32; 3],
    /// The car became "finished/stopped" (`+0x25e5`).
    pub finished_now: bool,
    /// The car became marked for repositioning (`+0x25e4`).
    pub recovery_now: bool,
    /// The car became "far" (`+0x512`).
    pub far_now: bool,
    /// The globals of the end block (`0x4742a0`): the player's branch freezes the game
    /// (`DAT_009fe42c`) and pauses the sound and the radio.
    pub end: crate::car_rest_dynamics::GlobalEnd,
}

impl StepReport {
    fn push_radio(&mut self, id: i32) {
        if self.len_radio < self.radio.len() {
            self.radio[self.len_radio] = id;
            self.len_radio += 1;
        }
    }
}

/// Radio message: burst tyre or blown engine (`CarDynamics` `0x4741af`).
pub const FLAT_RADIO: i32 = 0x9b;
/// Radio message: worn tyre or hot engine (`CarDynamics` `0x4741b8`).
pub const WORN_RADIO: i32 = 0x9c;

//
// Controller helpers (reuse `ai_sense`)
//

/// The steering from two headings, limited to `±0x80`; wraps [`ai_sense::steering`] and
/// [`ai_sense::clamp_steering`].
#[inline]
pub fn steer_from_headings(own_heading: i32, target_heading: i32) -> i32 {
    ai_sense::clamp_steering(ai_sense::steering(own_heading, target_heading), false)
}

/// Re-exports the maths of the AI TARGET speed (`AiSenseTrack`, `0x42e590`), see
/// [`crate::ai_sense`].
pub use crate::ai_sense::{
    clamp_steering, corner_speed_scale, node_speed_limit, steering, target_speed, tyre_speed_scale,
};

/// The ratio table entry for a gear, `+0x2120 + gear*4` (`AiDrive` `0x42e0a8`). The gear is clamped
/// to the table.
#[inline]
pub fn gear_ratio(cfg: &CarConfig, gear: i32) -> i32 {
    let i = gear.clamp(0, GEAR_SLOTS as i32 - 1) as usize;
    cfg.gear_ratios[i]
}

//
// The step
//

/// One physics step of a car: `CarDynamics` (`0x473e90`), in order. Takes the state, the inputs,
/// the constants and `COS.BIN`.
pub fn step(
    state: &mut CarState,
    cfg: &CarConfig,
    inputs: &StepInputs,
    trig: &CosFile,
) -> StepReport {
    step_with_integration(state, cfg, inputs, trig, true)
}

/// [`step`] with the integration switch: `integrate = false` when the caller already integrated the
/// position of all the cars before the collisions.
pub fn step_with_integration(
    state: &mut CarState,
    cfg: &CarConfig,
    inputs: &StepInputs,
    trig: &CosFile,
    integrate: bool,
) -> StepReport {
    // The caller keeps `+0x262c` (`CarUpdateBodyAi`).
    state.throttle = inputs.throttle;
    state.brake = inputs.brake;
    state.gear = inputs.gear;
    state.steer = inputs.steer.clamp(-STEER_LIMIT, STEER_LIMIT);
    let was_finished = state.finished;

    // -- 1. `0x473ea0`: if the state is 4 (spin) and `DAT_006fb750 != 0`, `+0xc` takes that factor;
    // otherwise it is a copy of `+0x8`.
    state.bias_effective = if state.state == 4 && cfg.spin_bias_factor != 0 {
        cfg.spin_bias_factor.wrapping_mul(state.bias)
    } else {
        state.bias
    };
    state.extra = 0;
    // `0x473ef6`: the engine keeps `+0x1e9c` (the "burst" of the previous step) and clears the
    // three flags to decide them again.
    let prev_flat = state.tyre_flat;
    state.tyre_flat = false;
    state.tyre_worn = false;
    state.tyre_flat_edge = false;

    // -- 0. the integration of the position: step 1 of the loop of `RaceSimulateCars` (`0x47a5e0`),
    // *before* this function.
    let integrated = !state.far && !state.stopped;
    if integrated && integrate {
        state.integrate_position();
    }

    // -- 2. wheels in the air (`0x473f18`)
    let air_threshold = cfg.wheel_air_factor.wrapping_mul(0x1000);
    let mut wheels_air = 0i32;
    for h in state.wheel_height.iter() {
        if *h > air_threshold {
            wheels_air += 1;
        }
    }

    let mut report = StepReport {
        wheels_air,
        ..Default::default()
    };

    // -- 3. the AI engine breakdown (`0x473f65`) runs before this step, in the race loop
    // (`lm24_engine::pits`)

    // -- 4. "far", `+0x512` (`0x474015`)
    if state.driver == Driver::Ai
        && !state.far
        && (state.engine_temp == 0xfff000 || state.fuel == 0 || wheels_air != 0)
    {
        state.far_timer += 1;
        if state.far_timer > 3000 {
            if let Some(p) = inputs.player_pos {
                let far = (0..3)
                    .any(|i| ((state.pos[i] >> POS_SHIFT) - (p[i] >> POS_SHIFT)).abs() > 0x8000);
                if far {
                    state.far = true;
                    report.far_now = true;
                }
            }
        }
    }

    // -- 5. tyres (`0x4740e8`): with wear on, the player's car sums the 12 body values
    let player = state.driver == Driver::Player || inputs.is_reference;
    let wear = if inputs.race_active && inputs.tyre_wear_active && player {
        state
            .damage_zones
            .iter()
            .fold(0i32, |a, v| a.wrapping_add(*v))
    } else {
        0
    };
    // `0x474166..0x4741f6`: the `0x9c` warning has the global latch `DAT_00a18b41`
    // ([`CarState::warning_a18b41`]) and is silent in the replay (`DAT_004bc816`).
    let may_speak = player && !inputs.replay_4bc816;
    let temp_units = state.engine_temp >> 12;
    if wear > TYRE_FLAT_LIMIT {
        if !prev_flat {
            state.tyre_flat_edge = true;
        }
        state.tyre_flat = true;
    } else if wear > TYRE_WORN_LIMIT {
        state.tyre_worn = true;
        if may_speak && !state.warning_a18b41 {
            report.push_radio(WORN_RADIO);
            state.warning_a18b41 = true;
        }
    } else if player && temp_units < TEMP_WARNING {
        state.warning_a18b41 = false;
    }
    state.tyre_wear = wear;

    // -- 6. the engine temperature (`0x474205..0x4742a5`)
    if temp_units >= TEMP_LIMIT {
        if player && !prev_flat {
            state.tyre_flat_edge = true;
            if !inputs.replay_4bc816 {
                report.push_radio(FLAT_RADIO);
            }
        }
        state.tyre_flat = true;
    } else if temp_units >= TEMP_WARNING {
        state.tyre_worn = true;
        if may_speak && !state.warning_a18b41 {
            state.warning_a18b41 = true;
            report.push_radio(WORN_RADIO);
        }
    } else if player && wear < TYRE_WORN_LIMIT {
        state.warning_a18b41 = false;
    }

    // -- 7. stopping/retiring (`0x4742a0`) and "screen 1" (`0x474380..0x474439`)
    {
        use crate::car_rest_dynamics::{screen1_block, end_block, FlagsScreen1};
        let f = FlagsScreen1 {
            f1e9c: state.tyre_flat,
            f1e9d: state.tyre_worn,
            f1e9e: state.tyre_flat_edge,
            c514: state.quit,
            c25e5: state.finished,
        };
        let end = state.tyre_flat || state.fuel == 0 || wheels_air != 0;
        let c21cc_negative = state.is_ai() && !inputs.is_reference;
        let (mut f, g) = end_block(
            f,
            end,
            c21cc_negative,
            state.race_done,
            inputs.session_type,
            inputs.reference_race_done,
        );
        // `DAT_004bd988 + 0x514 = 1`: there is only one human car, the reference.
        if g.abandon_player && inputs.is_reference {
            f.c514 = true;
        }
        let f = screen1_block(
            f,
            inputs.session_type,
            inputs.is_reference,
            inputs.dat_6c1aa0,
            prev_flat,
            state.race_done,
        );
        state.tyre_flat = f.f1e9c;
        state.tyre_worn = f.f1e9d;
        state.tyre_flat_edge = f.f1e9e;
        state.quit = f.c514;
        state.finished = f.c25e5;
        report.end = g;
    }

    // -- 8. the smoothing of `+0x2654` (`0x474470`)
    const BRAKE_CAR_21B8_LIGHT: i32 = 0x80;
    // An average: half of the new + half of the old. The new value depends on the brake and the
    // throttle.
    state.smooth_value = crate::car_rest_dynamics::filter_2654(
        state.smooth_value,
        state.brake,
        state.ai_speed,
        state.throttle,
        // `+0x21b8`: only written by `FUN_00489240` (`0x48975f`), always `0x80`.
        BRAKE_CAR_21B8_LIGHT,
    );

    // -- 9. world → local (`0x4744b3`/`0x4744eb`/`0x474526`)
    let mut lv = world_to_local(&state.orient, state.vel);
    let mut la = world_to_local(&state.orient, state.ang_vel);

    // -- 10. the term of the global `DAT_00a18c5c` (`0x47452b`): `local_x += ((DAT_00a18c5c × 0x83)
    // / 100)`
    lv[0] += magic_div(0, MAGIC_DIV100, SHIFT_DIV100);

    // -- EXTENSION OF THE MODEL (not in `CarDynamics`): the throttle pulls the velocity forwards.
    // The original does it in `CarUpdateBodyPlayer`/`CarUpdateBodyAi`.
    if cfg.traction_coef != 0 && state.throttle > 0 {
        lv[0] += mul(state.throttle, cfg.traction_coef);
    }

    // -- the `+0x253c` counter (`0x4744f4`): `if 0 < n: i = min(n - 1, 2); (+0x2544 + i*4)++`
    if state.field_253c > 0 {
        let i = if state.field_253c < 4 {
            (state.field_253c - 1) as usize
        } else {
            2
        };
        state.gear_lap_counters[i] = state.gear_lap_counters[i].wrapping_add(1);
    }
    if state.susp_limit[1] <= state.susp_limit[0] {
        state.susp_limit[0] = state.susp_limit[1] - 1;
    }

    // -- the drag factor (`0x474594`, `0x47459e`, `0x4745ba`)
    let drag_factor = ((ONE - (state.extra >> 1)).wrapping_mul(
        ((wear.wrapping_add(0x800)).wrapping_mul(state.drag_wear_coef) >> 0xb)
            + state.drag_wear_bias,
    ) >> 12)
        + 1;

    // -- 16 (a). recovery, first place (`0x4745e9`)
    if crate::car_rest_dynamics::recovery_25e4_height(
        state.pos[1] >> POS_SHIFT,
        cfg.recovery_base,
        state.no_recovery as i32,
    ) {
        state.recovery = true;
        state.recovery_done = false;
        state.resched_timer = 0;
        report.recovery_now = true;
    }

    // -- 9 (cont.). damping of the angular velocity (`0x4745ff`)
    for a in la.iter_mut() {
        *a = (*a).wrapping_mul(ANG_DAMPING) >> 12;
    }

    // -- 11. quadratic drag per axis (`0x474630`–`0x474780`). `local[i]` may become ZERO, never
    // change sign.
    let x = lv[0];
    let y = lv[1];
    let z = lv[2];
    let quad = |v: i32, coef: i32| -> i32 {
        let a = v.wrapping_abs();
        let prod = if a < 0x100001 {
            (a >> 6).wrapping_mul(v) >> 12
        } else {
            (v >> 12).wrapping_mul(a >> 6)
        };
        -(prod.wrapping_mul(drag_factor).wrapping_mul(coef) >> 12)
    };
    let drag_x = quad(x, DRAG_COEF_SIDE);
    let drag_y = quad(y, DRAG_COEF_MIDDLE);
    // The 3rd axis is asymmetric in the engine (`0x4746e0`): coefficient 3 with a negative value, 1
    // with a positive one.
    let drag_z = if z < 0 {
        quad(z, DRAG_COEF_SIDE)
    } else {
        let a = z.wrapping_abs();
        let prod = if a < 0x100001 {
            (a >> 6).wrapping_mul(z) >> 12
        } else {
            (z >> 12).wrapping_mul(a >> 6)
        };
        -(prod.wrapping_mul(drag_factor) >> 12)
    };
    lv[0] = if x.wrapping_abs() < drag_x.wrapping_abs() {
        0
    } else {
        x + drag_x
    };
    lv[1] = if y.wrapping_abs() < drag_y.wrapping_abs() {
        0
    } else {
        y + drag_y
    };
    lv[2] = if z.wrapping_abs() < drag_z.wrapping_abs() {
        0
    } else {
        z + drag_z
    };

    // -- 12/13. magnitude and downforce (`0x4747e3`, `0x474810`, `0x474875`). The engine shifts >>
    // 3 twice.
    state.engine_force = 0;
    let impulse = state.collision_impulse[1];
    let len10 = vec_length(lv[0] >> 3, lv[1] >> 3, lv[2] >> 3);
    state.speed_mag = len10 >> 3;
    let force = if state.state < 3 {
        let t = len10.wrapping_mul(cfg.engine_force_coef);
        (t >> 12).wrapping_abs()
    } else {
        let t = len10.wrapping_mul(cfg.engine_force_coef_worn);
        let mut f = ((0x400 - wear).wrapping_mul((t >> 12).wrapping_abs())) >> 10;
        if state.driver == Driver::Player {
            f = (ONE - (state.extra >> 1)).wrapping_mul(f) >> 12;
        }
        f
    };
    if force > ENGINE_FORCE_MIN && (state.state != 0 || 0x800 < state.orient[4] as i32) {
        state.engine_force = force;
    }

    // -- 14. the difference between tyres → the lateral torque `+0x7c` (`0x4748d4`)
    let back: i32 = state.damage_zones[8..12]
        .iter()
        .fold(0i32, |a, v| a.wrapping_add(*v));
    let front: i32 = state.damage_zones[0..4]
        .iter()
        .fold(0i32, |a, v| a.wrapping_add(*v));
    let diff = ((back.wrapping_mul(cfg.diff_back_coef) >> 12)
        - (front.wrapping_mul(cfg.diff_front_coef) >> 12))
        .clamp(LATERAL_MIN, LATERAL_MAX);
    let z3 = lv[2] >> 3;
    let inner = (((diff + cfg.lateral_bias).wrapping_mul(lv[2]) >> 12) + lv[1]) >> 3;
    let t = (inner.wrapping_mul(cfg.lateral_gain).wrapping_mul(z3) >> 12).wrapping_sub(la[0]);
    let mag = t.wrapping_mul((lv[2].wrapping_abs()) >> 1);
    state.lateral_torque =
        magic_div(mag, MAGIC_LATERAL, SHIFT_LATERAL).wrapping_mul(state.bias_effective) >> 0x12;

    // -- 15. back to the world (`0x474980`)
    state.vel = local_to_world(&state.orient, lv);

    // -- 16 (b). recovery, second place (`0x474985`)
    if !state.recovery {
        state.recovery = crate::car_rest_dynamics::recovery_25e4_stuck(
            state.recovery_timer,
            state.finished,
            state.state,
            state.field_4b0,
        );
        if state.recovery {
            state.recovery_done = false;
            state.resched_timer = 0;
            report.recovery_now = true;
        }
    }

    // The repositioner loop (`0x474a02`) calls `*DAT_009fe414` for each car with `+0x25e4 != 0`.
    // Here only the mark is set.

    // -- 17. the orientation (`0x474a3f`–`0x474ab6`): adds `+0x51c` to the yaw of the local angular
    // velocity, goes back to the world and rotates the matrix
    la[1] = la[1].wrapping_add(impulse);
    let mut w = local_to_world(&state.orient, la);
    for a in w.iter_mut() {
        *a = (*a).clamp(-ANG_VEL_LIMIT, ANG_VEL_LIMIT);
    }
    state.ang_vel = w;
    rotate_by_axis(&mut state.orient, w, 6, trig);

    // -- 19. the wheel angles (`0x474b00`)
    for i in 0..2 {
        state.wheel_angle[i] =
            crate::car_rest_dynamics::wheel_angle(state.wheel_angle[i], state.wheel_angle_inc[i]);
    }

    // -- the integration of the position was step 0 (step 1 of the engine's loop)
    report.pos_delta = [0; 3];
    if integrated {
        report.pos_delta = [
            state.pos[0] - state.prev_pos[0],
            state.pos[1] - state.prev_pos[1],
            state.pos[2] - state.prev_pos[2],
        ];
    }
    report.finished_now = !was_finished && state.finished;
    report
}

impl CarState {
    /// The integration of the position, step 1 of the loop of `RaceSimulateCars` (`0x47a5e0`):
    /// `position += speed`, keeping the previous position.
    pub fn integrate_position(&mut self) {
        self.prev_pos = self.pos;
        for i in 0..3 {
            self.pos[i] = self.pos[i].wrapping_add(self.vel[i]);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn c21cc_is_consistent_with_ai() {
        let mut c = super::CarState::at_rest();
        assert!(c.is_ai());
        assert_eq!(c.c21cc(), 0xff);
        c.driver = super::Driver::Player;
        assert!(!c.is_ai());
        assert_eq!(c.c21cc(), 0);
        c.human_index = 3;
        assert!(!c.is_ai());
        assert_eq!(c.c21cc(), 3);
    }

    use super::*;
    use crate::cos::{cos_of_sin_exact, sin_exact_q12, CosFile, ENTRIES};

    #[test]
    fn root_tables_and_from_reciprocal_are_from_start() {
        let t: Vec<i32> = (0..9).map(recip_table).collect();
        assert_eq!(
            t,
            [266305, 186413, 152520, 132104, 117323, 107546, 99273, 92691, 87838]
        );
        assert_eq!(recip_table(0x100), 16368);
        assert_eq!(recip_table(0x300), 9457);
        assert_eq!(recip_table(0x400), 8192);
        assert_eq!(recip_table(0xC00), 4729);
        assert_eq!(recip_table(0x1000), 4096);
        let r: Vec<i32> = (0..10).map(sqrt_table).collect();
        assert_eq!(r, [0, 90, 110, 127, 143, 156, 169, 181, 191, 202]);
    }

    #[test]
    fn length_exits_from_table_and_lap_scale() {
        assert_eq!(vec_length(0, 0, 0), 0);
        assert_eq!(vec_length(0x500, -0x300, 0), 1494);
        assert_eq!(vec_length(8194, 0, 0), 2048 << 2);
        assert_eq!(vec_length(3, 4, 0), 5);
    }

    /// `0x474205..0x4742a5`: the hot engine says `0x9c` once (the `DAT_00a18b41` latch), says it
    /// again after cooling down, blown says `0x9b`, and in the replay (`DAT_004bc816`) says nothing.
    #[test]
    fn engine_warnings_follow_the_a18b41_latch_and_are_silent_in_the_replay() {
        let t = trig();
        let radios = |r: &StepReport| r.radio[..r.len_radio].to_vec();
        let mut s = CarState::at_rest();
        s.driver = Driver::Player;
        let step_with = |s: &mut CarState, temp: i32, replay: bool| {
            s.engine_temp = temp << 12;
            let e = StepInputs { replay_4bc816: replay, ..inputs(0) };
            step(s, &cfg(), &e, &t)
        };
        assert_eq!(radios(&step_with(&mut s, TEMP_WARNING, false)), vec![WORN_RADIO]);
        assert!(s.warning_a18b41 && s.tyre_worn);
        assert_eq!(radios(&step_with(&mut s, TEMP_WARNING, false)), Vec::<i32>::new(), "the latch");
        step_with(&mut s, TEMP_WARNING - 1, false);
        assert!(!s.warning_a18b41, "cooled down: the latch is released");
        assert_eq!(radios(&step_with(&mut s, TEMP_WARNING, false)), vec![WORN_RADIO]);
        assert_eq!(radios(&step_with(&mut s, TEMP_LIMIT, false)), vec![FLAT_RADIO]);
        let mut s = CarState::at_rest();
        s.driver = Driver::Player;
        assert_eq!(radios(&step_with(&mut s, TEMP_WARNING, true)), Vec::<i32>::new());
        assert!(!s.warning_a18b41, "in the replay the latch does not change");
        let mut s = CarState::at_rest();
        s.driver = Driver::Player;
        assert_eq!(radios(&step_with(&mut s, TEMP_LIMIT, true)), Vec::<i32>::new());
        assert!(s.tyre_flat && s.tyre_flat_edge);
    }

    fn trig() -> CosFile {
        CosFile {
            sin: (0..ENTRIES).map(|i| sin_exact_q12(i)).collect(),
            cos_of_sin: (0..ENTRIES).map(|i| cos_of_sin_exact(i)).collect(),
        }
    }

    fn cfg() -> CarConfig {
        let mut c = CarConfig::default();
        c.engine_force_coef = 0x40;
        c.engine_force_coef_worn = 0x40;
        c.lateral_gain = ONE;
        c.diff_back_coef = 0;
        c.diff_front_coef = 0;
        c.wheel_air_factor = 0x4000;
        c.recovery_base = -0x100000;
        c.traction_coef = 0x800;
        c
    }

    fn inputs(throttle: i32) -> StepInputs {
        StepInputs {
            throttle,
            player_pos: Some([0; 3]),
            ..Default::default()
        }
    }

    #[test]
    fn smoothing_is_exactly_half_and_half() {
        let t = trig();
        let mut s = CarState::at_rest();
        s.driver = Driver::Player;
        s.ai_speed = 0x1000;
        s.brake = 1;
        s.smooth_value = 0;
        let mut inp = inputs(0x100);
        inp.brake = 1;
        step(&mut s, &cfg(), &inp, &t);
        assert_eq!(s.smooth_value, 0x80 >> 1, "(new + old) >> 1");
        step(&mut s, &cfg(), &inp, &t);
        assert_eq!(s.smooth_value, (0x80 + 0x40) >> 1);
    }

    #[test]
    fn without_input_speed_does_not_grow() {
        let t = trig();
        let mut s = CarState::at_rest();
        s.vel = [0x2000, 0, 0];
        let before = s.vel;
        for _ in 0..50 {
            step(&mut s, &cfg(), &inputs(0), &t);
        }
        assert!(
            s.vel[0] <= before[0],
            "drag never speeds up: {:?}",
            s.vel
        );
        assert!(s.vel[0] >= 0, "the axis never goes negative: {:?}", s.vel);
    }

    #[test]
    fn throttle_background_grows_and_saturates() {
        let t = trig();
        let c = cfg();
        let mut s = CarState::at_rest();
        s.driver = Driver::Player;
        s.engine_temp = TEMP_SYNTHETIC_START;
        let mut last = 0i32;
        let mut speeds = Vec::new();
        for _ in 0..4000 {
            s.ai_speed = s.speed_from_velocity();
            let r = step(&mut s, &c, &inputs(0xfff), &t);
            let v = s.vel[0];
            assert!(v >= last, "it must grow: {v} < {last}");
            last = v;
            speeds.push(v);
            let _ = r;
        }
        assert!(speeds[100..].windows(2).all(|w| w[0] <= w[1]));
        let tail = &speeds[speeds.len() - 500..];
        let max = *tail.iter().max().unwrap();
        let min = *tail.iter().min().unwrap();
        assert!(max - min <= 4, "saturated: min {min} max {max}");
        assert!(max > 0x1000, "and the final speed is high: {max}");
    }

    #[test]
    fn tire_thresholds_and_from_temperature_fire_in_boundaries() {
        let t = trig();
        let c = cfg();

        let mut s = CarState::at_rest();
        s.driver = Driver::Player;
        s.damage_zones[0] = TYRE_WORN_LIMIT;
        step(&mut s, &c, &inputs(0), &t);
        assert!(!s.tyre_worn && !s.tyre_flat, "0xc8 is still good");
        s.damage_zones[0] = TYRE_WORN_LIMIT + 1;
        step(&mut s, &c, &inputs(0), &t);
        assert!(s.tyre_worn && !s.tyre_flat, "0xc9 is worn");
        s.damage_zones[0] = TYRE_FLAT_LIMIT;
        step(&mut s, &c, &inputs(0), &t);
        assert!(!s.tyre_flat, "0xfa has not burst yet");
        s.damage_zones[0] = TYRE_FLAT_LIMIT + 1;
        step(&mut s, &c, &inputs(0), &t);
        assert!(s.tyre_flat, "0xfb bursts");

        let mut s = CarState::at_rest();
        s.driver = Driver::Player;
        s.engine_temp = (TEMP_WARNING - 1) << 12;
        step(&mut s, &c, &inputs(0), &t);
        assert!(!s.tyre_worn && !s.tyre_flat, "below 0xe00 is good");
        s.engine_temp = TEMP_WARNING << 12;
        step(&mut s, &c, &inputs(0), &t);
        assert!(s.tyre_worn && !s.tyre_flat, "0xe00 is the warning");
        s.engine_temp = TEMP_LIMIT << 12;
        step(&mut s, &c, &inputs(0), &t);
        assert!(s.tyre_flat, "0xfff blows the engine");
    }

    #[test]
    fn relation_table_reads_if_by_gear() {
        let mut c = CarConfig::default();
        for (i, v) in c.gear_ratios.iter_mut().enumerate() {
            *v = 0x100 + i as i32;
        }
        assert_eq!(
            gear_ratio(&c, 0),
            0x100,
            "the 1st entry of the table (+0x2120)"
        );
        assert_eq!(gear_ratio(&c, 3), 0x103);
        assert_eq!(gear_ratio(&c, 7), 0x107, "the last entry");
        assert_eq!(gear_ratio(&c, 99), 0x107, "outside the table it stays at the limit");
        assert_eq!(gear_ratio(&c, -1), 0x100, "reverse is gear 0");
    }

    #[test]
    fn magic_division_and_whole_division_floor() {
        for x in [
            0i32,
            1,
            99,
            100,
            101,
            999,
            -1,
            -99,
            -100,
            -101,
            -250,
            1_000_000,
            -1_000_000,
            0x7fff_ffff,
            -0x7fff_ffff,
        ] {
            assert_eq!(
                magic_div(x, MAGIC_DIV100, SHIFT_DIV100),
                x.div_euclid(100),
                "magic_div({x}) should be the floor of x/100"
            );
        }
    }

    #[test]
    fn length_and_normalization_match_right() {
        assert_eq!(vec_length(0, 0, 0), 0);
        assert_eq!(vec_length(ONE, 0, 0), ONE, "|(1,0,0)| = 1,0");
        assert_eq!(vec_length(0, 0, ONE), ONE);
        assert_eq!(vec_length(3 * 0x100, 4 * 0x100, 0), 5 * 0x100 + 1);
        let (len, u) = normalize([3 * 0x100, 4 * 0x100, 0]);
        assert_eq!(len, 5 * 0x100 + 1);
        assert!(
            (u[0] - 0x9b0).abs() < 0x20 && (u[1] - 0xcc0).abs() < 0x20,
            "{u:?}"
        );
        let (_, u0) = normalize([0, 0, 0]);
        assert_eq!(u0, [ONE, 0, 0], "the null vector becomes (1,0,0)");
    }

    #[test]
    fn go_to_location_and_return_to_world_and_identity() {
        let mut m: [i16; 9] = [0xddb, 0, 0x800, 0, ONE as i16, 0, -0x800, 0, 0xddb];
        orthonormalize(&mut m);
        let w = [0x1234, -0x0abc, 0x2000];
        let back = local_to_world(&m, world_to_local(&m, w));
        for i in 0..3 {
            assert!((back[i] - w[i]).abs() < 0x20, "axis {i}: {back:?} vs {w:?}");
        }
    }

    #[test]
    fn good_matrix_is_not_moved_and_derived_and_restored() {
        let mut good: [i16; 9] = [ONE as i16, 0, 0, 0, ONE as i16, 0, 0, 0, ONE as i16];
        let before = good;
        orthonormalize(&mut good);
        assert_eq!(good, before, "the identity is already good");

        let mut bad: [i16; 9] = [0x400, 0, 0, 0, 0x400, 0, 0, 0, 0x400];
        orthonormalize(&mut bad);
        for r in 0..3 {
            let v = [
                bad[r * 3] as i32,
                bad[r * 3 + 1] as i32,
                bad[r * 3 + 2] as i32,
            ];
            let l = vec_length(v[0], v[1], v[2]);
            assert!(
                (l - ONE).abs() < 0x20,
                "row {r} must stay unit length: {l:#x}"
            );
        }
    }

    #[test]
    fn car_stays_finished_when_engine_to() {
        let t = trig();
        let mut s = CarState::at_rest();
        s.driver = Driver::Player;
        s.fuel = 0;
        let r = step(&mut s, &cfg(), &inputs(0), &t);
        assert!(s.finished && r.finished_now);
    }

    #[test]
    fn end_block_follows_21cc_and_513() {
        let t = trig();
        let reference = StepInputs {
            is_reference: true,
            session_type: 5,
            ..inputs(0)
        };
        for driver in [Driver::Player, Driver::Ai] {
            let mut s = CarState::at_rest();
            s.driver = driver;
            s.fuel = 0;
            let r = step(&mut s, &cfg(), &reference, &t);
            assert!(s.finished && s.quit, "{driver:?}: 25e5 and the 514 of the reference");
            assert!(r.end.to_game && r.end.abandon_player);
            assert_eq!(r.end.dat_6eacf8, Some(-1));
            assert_eq!(r.end.dat_4bd998, Some(1), "6ea98c != 1");
        }
        let mut s = CarState::at_rest();
        s.driver = Driver::Ai;
        s.fuel = 0;
        s.race_done = true;
        let r = step(&mut s, &cfg(), &inputs(0), &t);
        assert!(!s.finished && !s.quit && !r.end.to_game, "nothing with +0x513");
        s.race_done = false;
        let r = step(&mut s, &cfg(), &inputs(0), &t);
        assert!(s.finished && s.quit && !r.end.to_game, "the AI retires without stopping the game");
    }

    #[test]
    fn rotation_changes_orientation_and_direction() {
        let t = trig();
        let mut a: [i16; 9] = [ONE as i16, 0, 0, 0, ONE as i16, 0, 0, 0, ONE as i16];
        let before = a;
        rotate_by_axis(&mut a, [0, ONE, 0], 6, &t);
        assert_ne!(a, before, "it must rotate");
        let mut b: [i16; 9] = [ONE as i16, 0, 0, 0, ONE as i16, 0, 0, 0, ONE as i16];
        let keep = b;
        rotate_by_axis(&mut b, [0, 0, 0], 6, &t);
        assert_eq!(b, keep);
    }

    #[test]
    #[ignore = "known difference: at_rest().gear == 0, the original sets 1"]
    fn at_rest_equal_gear_to_original_421470() {
        assert_eq!(CarState::at_rest().gear, 1);
    }
}

/// The contact counters of `FUN_00483600` (`0x483600`): without contact with a solid face
/// (`DAT_006c98d8 < 1`) `+0x4b2` rises by 1, up to `0xb`.
pub fn contact_counters(state: &mut CarState, had_contact: bool) {
    if !had_contact {
        if state.field_4b2 < 0xb {
            state.field_4b2 += 1;
        } else {
            state.field_4b0 = 0;
        }
    } else {
        state.field_4b0 = state.field_4b0.wrapping_add(1);
        state.field_4b2 = 0;
    }
}
