//! The end camera (`FUN_00401c20`): the view after retiring (RETIRE / END PRACTICE) or finishing
//! the race.
//!
//! The HUD `FUN_00406f00` (`0x40702b..0x407084`) sets `0x4a92c8 = 1` when `9fe42c != 0` and
//! (`player+0x513` or `DAT_004bd998`); the player's camera dispatch (`FUN_0040ee90`) then calls
//! this camera.

use crate::branches::Camera2;

/// `FUN_00452fa0(M, 0x16)`: the Y angle (table of 4096).
pub const ANGLE_Y: i32 = 0x16;
/// `FUN_00452f40(M, 0xf)`: the X angle.
pub const ANGLE_X: i32 = 0xf;
/// `FUN_00448950(0x73a)`: the length of the vector (u).
pub const DISTANCE: i32 = 0x73a;
/// `DAT_006fd41c = y + 0x172`: the height above the car (u).
pub const HEIGHT: i32 = 0x172;
/// `DAT_006ee074 = 0x44960000` (1200.0f): the focal length of this camera (the chase one is
/// `0x6c9fb0`).
pub const FOCAL: f32 = 1200.0;

fn sine(a: i32) -> i32 {
    i32::from(lm24_data::cos::sin_exact_q12((a & 0xfff) as usize))
}

fn cosine(a: i32) -> i32 {
    sine((a & 0xfff) + 0x400)
}

/// The 3rd column of `R_y(0x16) · R_x(0xf)` (`FUN_00452e00`, `a·b >> 12` per element).
pub fn column_z() -> [i32; 3] {
    let (sy, cy) = (sine(ANGLE_Y), cosine(ANGLE_Y));
    let (sx, cx) = (sine(ANGLE_X), cosine(ANGLE_X));
    [(sy * cx) >> 12, sx, (cy * cx) >> 12]
}

/// The camera offset from the car, in u: `X/Z = column · 0x73a >> 12` (`FUN_00447bc0`, clamped to
/// i16).
pub fn displacement() -> [i32; 3] {
    let c = column_z();
    let scale = |v: i32| ((v * DISTANCE) >> 12).clamp(-0x8000, 0x7fff);
    [scale(c[0]), HEIGHT, scale(c[2])]
}

/// The end camera for the car at `pos` (raw, Q6): the eye in u and the axes, whose 3rd row is the
/// view direction.
pub fn end_camera(pos: [i32; 3]) -> Camera2 {
    let car = pos.map(|v| v >> 6);
    let d = displacement();
    let eye = [car[0] + d[0], car[1] + d[1], car[2] + d[2]];
    Camera2 {
        pos: eye,
        axes: crate::demo_camera::axes_of(d),
        published: eye,
    }
}

/// The vertical FOV of any focal length `DAT_006ee074`, by the same rule (against the 512 of the
/// chase camera).
pub fn focal_vertical_fov(focal: f32) -> f32 {
    2.0 * ((crate::GAME_VERTICAL_FOV * 0.5).tan() * 512.0 / focal).atan()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eye_stays_behind_and_above_car_in_world() {
        let d = displacement();
        assert_eq!(d[1], 0x172);
        assert!(d[2] > 1800 && d[2] <= DISTANCE, "{d:?}");
        assert!(d[0] > 50 && d[0] < 80, "{d:?}");
    }

    #[test]
    fn displacement_does_not_depend_from_car() {
        let a = end_camera([0, 0, 0]);
        let b = end_camera([64 * 1000, 64 * 50, -64 * 7000]);
        for k in 0..3 {
            assert_eq!(b.pos[k] - [1000, 50, -7000][k], a.pos[k]);
        }
        assert_eq!(a.axes, b.axes);
    }

    #[test]
    fn axes_are_one_complete_base() {
        let e = end_camera([0; 3]).axes.map(f32::from);
        let norm = |k: usize| (e[k] * e[k] + e[k + 1] * e[k + 1] + e[k + 2] * e[k + 2]).sqrt();
        assert!((norm(6) - 4096.0).abs() < 8.0, "{e:?}");
        assert!(norm(0) > 3900.0 && e[1].abs() <= 1.0, "{e:?}");
        assert!((e[0] - e[8]).abs() < 100.0 && (e[2] + e[6]).abs() < 8.0, "{e:?}");
    }

}
