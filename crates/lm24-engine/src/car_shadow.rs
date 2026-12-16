//! The car shadow.
//!
//! - Corners: `CarBuildPosePlayer` (`0x441170`) and `CarBuildPoseAi` (`0x4364f0`) project 4 corners
//!   of the object box (`O+0xcc..0xd6`), stretched by the sun, on the ground plane. The result goes
//!   to `O+0x98/+0xa0/+0xa8/+0xb0`, in `u`, on the world axes, relative to the car. `O+0xb8` tells
//!   whether there is a shadow.
//! - Drawing: `DrawObjectOverlay` (`0x4605c0`) draws a black quad with `a = 0x80` (`SetAlpha(1,
//!   −0x80)`), with depth test but no depth write, 100 `u` closer to the camera, with texture
//!   `0x6f4df8` (rounded corners) and UVs `0x6f4e08..14`.

/// `0x49c6f4`: gain for a small `sy` (`k = sy · 10`).
const SY_GAIN: f32 = 10.0;
/// `0x49c6f8`: from this `sy` on, `k = 1`.
const SY_FULL: f32 = 0.1;
/// `0x49c6f0`: the extra stretch backwards (`z0`).
const STRETCH_BEHIND: f32 = 1.5;
/// `0x49c6fc`: Q12 in `float`.
const Q12: f32 = 4096.0;
/// Minimum `N.y` (`CMP word [ESP+0x42], 0x64`).
const NY_MINIMUM: i32 = 0x64;
/// `O+0xca`: `CarDynamics` (`0x4745c2`, `0x474afb`) always writes `0xffff8000`.
pub const MINIMUM_GROUND: i32 = -32768;

/// `0x49fe34`: the shadow is 100 `u` closer to the camera (`max(near, z − 100)`).
pub const DEPTH_U_ADVANCE: f32 = 100.0;
/// The `a` of `SetAlpha(1, −0x80)`: replaces each vertex alpha (`d3ddll` `0x100077e0`).
pub const ALPHA: u8 = 0x80;

/// `FUN_00494cd0`: `float → int`, rounding down.
fn ftol(x: f32) -> i32 {
    x.floor() as i32
}

/// The engine's integer division (`IDIV` + `SAR EDX,0x1f` + `ADD`): the quotient drops by 1 with a
/// negative remainder.
fn engine_div(a: i32, b: i32) -> i32 {
    if b == 0 {
        return 0;
    }
    let q = a.wrapping_div(b);
    let r = a.wrapping_rem(b);
    q + if r < 0 { -1 } else { 0 }
}

/// `FUN_004489a0`: cuts to `i16`.
fn clamp_i16(v: i32) -> i32 {
    v.clamp(i32::from(i16::MIN), i32::from(i16::MAX))
}

/// The object box (`O+0xcc..0xd6`), as `FUN_00489240` writes it when the car is created:
/// `model+0xc8..0xd2` (min/max of x, y, z) after the recentring of `FUN_004551e0`.
pub fn object_box(model: [i16; 6], wheels: [(i32, i16); 2]) -> [i16; 6] {
    let mut c = [
        model[0].wrapping_add(8),
        model[1].wrapping_sub(8),
        model[2].wrapping_add(8),
        model[3].wrapping_sub(8),
        model[4].wrapping_add(8),
        model[5].wrapping_sub(8),
    ];
    for (x, r138) in wheels {
        let wide = x.wrapping_abs() + i32::from(r138);
        if i32::from(c[1]) < wide {
            c[1] = wide as i16;
            c[0] = (wide as i16).wrapping_neg();
        }
    }
    c
}

/// The box stretched by the sun (`0x441181..0x44138e`).
///
/// - `box_` = `[cc, ce, d0, d2, d4, d6]`;
/// - `orient` = the rows of the object matrix (`O+0xc..+0x1c`, Q12);
/// - `sun` = `0x6fd90a/0c/0e`.
pub fn box_to_sun(
    box_: [i16; 6],
    orient: [i16; 9],
    sun: [i16; 3],
    without_sun: bool,
) -> ([i32; 2], [i32; 2], [i32; 2]) {
    let [cc, ce, d0, d2, d4, d6] = box_;
    let eighth = ce >> 3;
    let mut x = [
        i32::from(cc.wrapping_sub(eighth)),
        i32::from(ce.wrapping_add(eighth)),
    ];
    let y = [i32::from(d0), i32::from(d2)];
    let mut z = [i32::from(d4), i32::from(d6)];
    if without_sun {
        return (x, y, z);
    }
    let s = sun.map(|v| -(f32::from(v) / Q12));
    let line = |i: usize| {
        (s[0] * f32::from(orient[i * 3])
            + s[1] * f32::from(orient[i * 3 + 1])
            + s[2] * f32::from(orient[i * 3 + 2]))
            / Q12
    };
    let (sx, sy, sz) = (line(0), line(1), line(2));
    let k = if sy < 0.0 {
        0.0
    } else if sy < SY_FULL {
        sy * SY_GAIN
    } else {
        1.0
    };
    let d2f = f32::from(d2);
    if sx < 0.0 {
        x[1] -= ftol(d2f * sx * k);
    } else {
        x[0] -= ftol(d2f * sx * k);
    }
    // An integer test on the `float` bits: `> 0` only for a positive `sz`.
    if sz.to_bits() as i32 > 0 {
        z[1] = ftol(sz * d2f * k + z[1] as f32);
    } else {
        z[0] = ftol(sz * d2f * k * STRETCH_BEHIND + z[0] as f32);
    }
    (x, y, z)
}

/// The ground plane under the car: normal `N` (Q12, `N.y > 0`) and a point `P` (`u`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundPlane {
    pub normal: [i32; 3],
    pub point: [i32; 3],
}

/// `0x42a570` (`VecNormalize(v, 4)`): `normalize_q12` on `i16`.
pub fn normalize_i16(v: [i16; 3]) -> [i16; 3] {
    let n = lm24_data::car_contacts::normalize_q12(v.map(i32::from));
    n.map(|c| c as i16)
}

/// With all 4 wheels on the ground (`0x44141a..0x441585`): `N = −(n₀+n₁+n₂+n₃)` in wrapping `i16`,
/// normalised; `P` = the mean of the 4 contact points (`>> 2`).
pub fn wheel_four_plane(
    face_normal: [[i16; 3]; 4],
    points: [[i32; 3]; 4],
) -> GroundPlane {
    let mut n = [0i16; 3];
    for f in face_normal {
        for k in 0..3 {
            n[k] = n[k].wrapping_sub(f[k]);
        }
    }
    let n = normalize_i16(n);
    let point = [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<i32>() >> 2);
    GroundPlane {
        normal: n.map(i32::from),
        point,
    }
}

/// Length of the body probe (`0x441263`: `local_28 = y − 0x5c8`).
pub const PROBE_U_RANGE: i32 = 0x5c8;

/// The ground without all 4 wheels (`CarBuildPosePlayer` `0x441236..0x4412e3`): a vertical probe
/// from the car centre, from `pos_u` to `pos_u − (0, 0x5c8, 0)` (`BodyGroundContact` `0x442720` on
/// the cached face first).
pub fn body_probe_plane(
    pos_u: [i32; 3],
    contact: Option<(&[i16; 3], i32)>,
) -> Option<GroundPlane> {
    let Some((n, t_q12)) = contact else {
        // Without a face, the object's minimum ground serves as a horizontal plane if it is less
        // than `0x5c8` below the car; otherwise there is no shadow.
        let below = pos_u[1] - MINIMUM_GROUND;
        return (below > 0 && below < PROBE_U_RANGE).then_some(GroundPlane {
            normal: [0, 0x1000, 0],
            point: [pos_u[0], MINIMUM_GROUND, pos_u[2]],
        });
    };
    Some(GroundPlane {
        normal: n.map(|v| -i32::from(v)),
        point: [
            pos_u[0],
            pos_u[1] + ((-PROBE_U_RANGE * t_q12) >> 12),
            pos_u[2],
        ],
    })
}

/// The 4 shadow corners (`O+0x98, +0xa0, +0xa8, +0xb0`), or `None` (`O+0xb8 = 0`).
///
/// - `orient` = `car+0xa4` (matrix `0x6c9b20`);
/// - `pos_u` = `car+0x18.. >> 6`;
/// - `minimum_ground` = `O+0xca`.
pub fn shadow_corners(
    box_: ([i32; 2], [i32; 2], [i32; 2]),
    orient: [i16; 9],
    pos_u: [i32; 3],
    plane: GroundPlane,
    minimum_ground: i32,
) -> Option<[[i16; 3]; 4]> {
    let n = plane.normal;
    if n[1] <= NY_MINIMUM {
        return None;
    }
    let (x, y, z) = box_;
    let h = minimum_ground - pos_u[1];
    let d = (n[0] * (plane.point[0] - pos_u[0])
        + n[1] * (plane.point[1] - pos_u[1])
        + n[2] * (plane.point[2] - pos_u[2]))
        >> 12;
    let m = |i: usize| i32::from(orient[i]);
    // Corner order (`0x441779..0x4417a2`): `|M[1][0]|` against `|M[1][2]|`, in 16 bits.
    let abs16 = |v: i16| (v ^ (v >> 15)).wrapping_sub(v >> 15);
    let corners: [[i32; 3]; 4] = if abs16(orient[5]) < abs16(orient[3]) {
        let e = if orient[4] < 0 { -m(3) } else { m(3) };
        let (ya, yb) = if e < 0 { (y[1], y[0]) } else { (y[0], y[1]) };
        [
            [x[1], ya, z[0]],
            [x[1], ya, z[1]],
            [x[0], yb, z[0]],
            [x[0], yb, z[1]],
        ]
    } else {
        let e = if orient[4] < 0 { -m(5) } else { m(5) };
        let (yp, yq) = if e > 0 { (y[1], y[0]) } else { (y[0], y[1]) };
        [
            [x[1], yp, z[0]],
            [x[1], yq, z[1]],
            [x[0], yp, z[0]],
            [x[0], yq, z[1]],
        ]
    };
    let mut out = [[0i16; 3]; 4];
    for (k, c) in corners.iter().enumerate() {
        // `0x447e30`: `r = M · c >> 12`, cut to `i16`.
        let r = [0, 1, 2].map(|i| {
            clamp_i16((m(i * 3) * c[0] + m(i * 3 + 1) * c[1] + m(i * 3 + 2) * c[2]) >> 12)
        });
        let (mut rx, mut rz) = (r[0], r[2]);
        let mut yy = engine_div((d - ((n[0] * rx + n[2] * rz) >> 12)) << 12, n[1]);
        if yy > 0 {
            yy = 0;
        } else if yy < h {
            let f = engine_div((h - yy) << 12, y[1] - y[0]);
            if f > 0x1000 {
                rx = 0;
                rz = 0;
            } else {
                rx -= (f * rx) >> 12;
                rz -= (f * rz) >> 12;
            }
            yy = h;
        }
        out[k] = [rx as i16, yy as i16, rz as i16];
    }
    Some(out)
}

/// Vertex order of the quad in `DrawObjectOverlay`, with the UVs: `0x98 (u0,v0)`, `0xa0 (u0,v1)`,
/// `0xb0 (u1,v1)`, `0xa8 (u1,v0)`. Returns the indices into [`shadow_corners`].
pub const QUAD_ORDER: [usize; 4] = [0, 1, 3, 2];

#[cfg(test)]
mod tests {
    use super::*;

    const ORIENT_CE: [i16; 9] = [-2941, -5, 2852, -9, 4095, -5, -2854, -8, -2940];
    const BOX_CE: [i16; 6] = [-156, 156, -49, 84, -318, 439];
    const SUN_CE: [i16; 3] = [-1753, -2433, 0];

    #[test]
    fn ce_sun_and_from_track_co4_hour() {
        let root = lm24_core::game_dir::root();
        let dir = lm24_core::game_dir::data_dir(&root).join("Colour");
        let Ok(set) = lm24_data::colour::ColourSet::load(&dir) else {
            println!("[skip] no game installation");
            return;
        };
        let tc = set.get(4).expect("track.co4");
        let hour = lm24_data::colour_map::seconds_day_hour(tc).expect("slot 3");
        assert_eq!(hour, 38964);
        let sun = crate::car::sun_base(crate::car::sun_direction(
            hour as i32,
            lm24_data::race_24h::DEFAULT_SUNRISE,
            lm24_data::race_24h::DEFAULT_SUNSET,
        ));
        assert_eq!(sun, SUN_CE.map(i32::from));
    }

    #[test]
    fn object_box_and_from_ce() {
        let model = [-161, 160, -75 + 18, 74 + 18, -387 + 61, 386 + 61];
        assert_eq!(object_box(model, [(140, 16), (140, 16)]), BOX_CE);
        assert_eq!(object_box(model, [(0, 0), (0, 0)])[..2], [-153, 152]);
    }

    #[test]
    fn sun_stretches_box() {
        let (x, y, z) = box_to_sun(BOX_CE, ORIENT_CE, SUN_CE, false);
        assert_eq!(x[0], -175, "cc − (ce >> 3)");
        assert_eq!(x[1], 175 + 26);
        assert_eq!(y, [-49, 84]);
        assert_eq!(z, [-356, 439]);
        let (x, _, z) = box_to_sun(BOX_CE, ORIENT_CE, SUN_CE, true);
        assert_eq!((x, z), ([-175, 175], [-318, 439]));
    }

    #[test]
    fn corners_match_with_ce() {
        let (mut x, y, z) = box_to_sun(BOX_CE, ORIENT_CE, SUN_CE, false);
        x[1] = 202;
        let plane = GroundPlane {
            normal: [0, 0x1000, 0],
            point: [0, -73, 0],
        };
        let c = shadow_corners((x, y, z), ORIENT_CE, [0, 0, 0], plane, MINIMUM_GROUND).unwrap();
        let ce = [
            [-393, -73, 115],
            [161, -73, -456],
            [-123, -73, 377],
            [431, -73, -194],
        ];
        for k in 0..4 {
            for i in [0, 2] {
                assert!(
                    (i32::from(c[k][i]) - ce[k][i]).abs() <= 1,
                    "corner {k}: {:?} against {:?}",
                    c[k],
                    ce[k]
                );
            }
            assert_eq!(c[k][1], -73);
        }
    }

    #[test]
    fn without_ground_has_no_shadow_and_y_does_not_pass_center() {
        let box_ = ([-100, 100], [-10, 10], [-200, 200]);
        let id = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        let tilted = GroundPlane {
            normal: [4096, 0x64, 0],
            point: [0; 3],
        };
        assert_eq!(
            shadow_corners(box_, id, [0; 3], tilted, MINIMUM_GROUND),
            None
        );
        let above = GroundPlane {
            normal: [0, 4096, 0],
            point: [0, 50, 0],
        };
        let c = shadow_corners(box_, id, [0; 3], above, MINIMUM_GROUND).unwrap();
        assert!(c.iter().all(|p| p[1] == 0));
    }

    #[test]
    fn without_face_serves_ground_minimum_if_is_near() {
        let p = body_probe_plane([5, MINIMUM_GROUND + 0x5c7, 9], None).unwrap();
        assert_eq!(p.normal, [0, 0x1000, 0]);
        assert_eq!(p.point, [5, MINIMUM_GROUND, 9]);
        assert!(body_probe_plane([5, MINIMUM_GROUND + 0x5c8, 9], None).is_none());
        assert!(body_probe_plane([5, MINIMUM_GROUND, 9], None).is_none());
    }

    #[test]
    fn four_wheel_plane_denies_normal() {
        let p = wheel_four_plane(
            [[0, -4096, 0]; 4],
            [[0, -70, 0], [4, -74, 0], [0, -72, 8], [0, -76, 0]],
        );
        assert_eq!(p.normal, [0, 4096, 0]);
        assert_eq!(p.point, [1, -73, 2]);
    }
}
