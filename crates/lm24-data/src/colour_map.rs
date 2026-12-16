//! The slot map of `track.coN` (`Data\Colour\track.co0` … `co33`): what each trio of values is and
//! how the game turns them into the light of the scene (`FUN_00466310`, `FUN_004669E0`,
//! `FUN_0045efc0`).

use crate::colour::{Rgb, TrackColour};

/// The magic of `slot 0` (`0x802F3B28`), equal in the 34 files and never read by the `.exe`.
pub const MAGIC: u32 = 0x802F_3B28;

/// The slot of the time of day (in 1/255 of a day).
pub const SLOT_HOUR: usize = 3;

//
// THE SCENE LIGHT: the 6 `i16` `FUN_0045efc0` reads at `0x6fe184…0x6fe194`
//

/// The slot of the sun trio (the direct light; `R`, with `G`/`B` at `+1`/`+2`),
/// `DAT_0070FBBC/C0/C4`, written by `FUN_00466310`.
pub const SLOT_SUN: usize = 7;

/// The slot of the sky ambient trio (`R`; `G`/`B` at `+1`/`+2`), `DAT_0070FBEC/F0/F4`.
pub const SLOT_ENVIRONMENT: usize = 19;

/// The slot of the light angle (`DAT_0070FBB4`). It is 0 in the 34 files.
pub const SLOT_ANGLE: usize = 5;

/// The `<< 6` that turns bytes `0…255` into the engine's `i16` (`0x466F4B`): `255 → 16320` = 4.0 in
/// Q12.
pub const LIGHT_SCALE: i32 = 1 << 6;

/// The amplitude of the sun vector (3000, `0x466FEB`), in Q12: `3000 / 4096 = 0.732`.
pub const SUN_AMPLITUDE: i32 = 3000;

/// The default sky ambient: trio `slot 19,20,21`, which is `(255,255,200)` in the 34 files (only
/// the sun changes).
pub const SKY_ENVIRONMENT: [u8; 3] = [255, 255, 200];

/// The light trio of a `track.coN`: the sun and the sky ambient (see [`scene_light`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackLight {
    /// The sun (`slot 7`): `(255,255,255)` in the sun, `(200,200,200)` in the rain, `(0,0,0)` in
    /// fog and at night.
    pub sun: Rgb,
    /// The sky ambient (`slot 19`): `(255,255,200)` in the 34 files.
    pub environment: Rgb,
    /// The angle in the file (`slot 5`): `0` in the 34.
    pub angle: u32,
}

/// The scene light as `FUN_0045efc0` reads it: 3 vectors (one per channel) of `(sun_c, 0,
/// ambient_c)`, already in Q12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneLight {
    /// Red: `(sun_r, 0, amb_r)` in Q12.
    pub red: [i16; 3],
    /// Green: `(sun_g, 0, amb_g)`.
    pub green: [i16; 3],
    /// Blue: `(sun_b, 0, amb_b)`.
    pub blue: [i16; 3],
}

/// The sun and ambient trio of this `track.coN`, if the six values fit in `u8` (they do in the 34
/// real files).
pub fn track_light(c: &TrackColour) -> Option<TrackLight> {
    Some(TrackLight {
        sun: c.rgb_at(SLOT_SUN)?,
        environment: c.rgb_at(SLOT_ENVIRONMENT)?,
        angle: c.word(SLOT_ANGLE)?,
    })
}

/// The sun component of a byte of the file with the day factor (`FUN_004669E0`,
/// `0x466F40`–`0x466FCC`).
pub fn sun_component(v: u8, day_factor: f64) -> i16 {
    let v = v as f64;
    let night = (v as i32) >> 2;
    let s = (night as f64 + (v - night as f64) * day_factor).trunc();
    (s as i32 * LIGHT_SCALE) as i16
}

/// The ambient component of a byte of the file (`FUN_00466310`, `0x4664A1`–`0x4664E6`): `trunc(v ·
/// f) << 6`.
pub fn environment_component(v: u8, day_factor: f64) -> i16 {
    ((v as f64 * day_factor).trunc() as i32 * LIGHT_SCALE) as i16
}

/// The scene light of a `track.coN` for a day factor (0 = night, 1 = day): the 3 vectors `(sun_c,
/// 0, ambient_c)` in Q12.
pub fn scene_light(c: &TrackColour, day_factor: f64) -> Option<SceneLight> {
    let t = track_light(c)?;
    let f = day_factor.clamp(0.0, 1.0);
    Some(SceneLight {
        red: [
            sun_component(t.sun.r, f),
            0,
            environment_component(t.environment.r, f),
        ],
        green: [
            sun_component(t.sun.g, f),
            0,
            environment_component(t.environment.g, f),
        ],
        blue: [
            sun_component(t.sun.b, f),
            0,
            environment_component(t.environment.b, f),
        ],
    })
}

/// The sine in Q12 (`4096` = 1.0): the table `DAT_004B619A` loaded from `COS.BIN`.
pub fn sine_q12(angle_q12: i32) -> i32 {
    let a = (angle_q12 & 0xFFF) as f64 * std::f64::consts::TAU / 4096.0;
    (a.sin() * 4096.0).round() as i32
}

/// The sun angle of `FUN_004669E0` (`0x466B9C`–`0x466C59`), in Q12: one half turn over the day and
/// the other over the night.
pub fn sun_angle(hour: i32, spawn: i32, per_: i32) -> i32 {
    const DAY: i32 = 86_400;
    let day = (per_ - spawn).max(1);
    let night = DAY - day;
    let modular = |v: i32| ((v % DAY) + DAY) % DAY;
    // The distance to midnight: noon is `spawn + day/2`.
    let night_half = (spawn + day / 2 + DAY / 2) % DAY;
    let d = modular(hour + DAY - night_half);
    let dist = d.min(DAY - d);
    let is_night = dist <= night / 2;
    let (since, window, extra) = if is_night {
        (modular(hour - per_), night.max(1), 180.0)
    } else {
        (modular(hour - spawn), day, 0.0)
    };
    // The angle in degrees: `0x466c1f`–`0x466c4c` (day) and `0x466bbb`–`0x466bee` (night, +180).
    let degrees = (since * 180) as f64 / window as f64 + extra;
    ((degrees * 4096.0 / 360.0).floor() as i32) & 0xFFF
}

/// The sun vector of `FUN_004669E0` (`0x466FD8`–`0x46704B`), in Q12 and with the amplitude
/// [`SUN_AMPLITUDE`] (3000).
pub fn sun_vector(hour: i32, spawn: i32, per_: i32, track_angle: u32) -> [i32; 3] {
    let a = ((track_angle_to_q12(track_angle)) & 0xFFF) as i32;
    let b = sun_angle(hour, spawn, per_);
    let sin = sine_q12;
    // `sin(v + 0x400)` = cos(v).
    let sa = sin(a);
    let ca = sin(a + 0x400);
    let sb = sin(b);
    let cb = sin(b + 0x400);
    let scale = |v: i32| (v * SUN_AMPLITUDE) >> 12;
    let x_base = -((scale(ca) * cb) >> 12);
    let y_base = -scale(sb);
    let z_base = -((scale(sa) * cb) >> 12);
    // the scene frame is y-down; ours is y-up.
    [x_base, -y_base, z_base]
}

/// `slot 5` converted to Q12 with the engine's own scale (`·4096/360`).
fn track_angle_to_q12(v: u32) -> i32 {
    ((v as f64 * 4096.0 / 360.0).trunc() as i32) & 0xFFF
}

/// The time of day in seconds: `slot 3 × 86400 / 255` (`0x466857`).
pub fn seconds_day_hour(c: &TrackColour) -> Option<u32> {
    c.word(SLOT_HOUR).map(|w| (w * 86_400) / 255)
}

/// Whether `slot 0` has the [`MAGIC`].
pub fn header_ok(c: &TrackColour) -> bool {
    c.word(0) == Some(MAGIC)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(slots: &[(usize, u32)]) -> TrackColour {
        let mut bytes = vec![0u8; crate::colour::FILE_BYTES];
        for &(s, v) in slots {
            bytes[s * 4..s * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        bytes[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        TrackColour::from_bytes(0, &bytes).unwrap()
    }

    #[test]
    fn hour_and_slot_three_over_255() {
        let night_half = file(&[(SLOT_HOUR, 0)]);
        assert_eq!(seconds_day_hour(&night_half), Some(0));
        let end = file(&[(SLOT_HOUR, 255)]);
        assert_eq!(seconds_day_hour(&end), Some(86_400));
        let co0 = file(&[(SLOT_HOUR, 150)]);
        assert_eq!(seconds_day_hour(&co0), Some(50_823));
    }

    #[test]
    fn header_and_magic_is_and_equal_in_all() {
        let c = file(&[]);
        assert!(header_ok(&c));
    }


    #[test]
    fn sun_is_four_times_more_day_strong_of_than_night_value() {
        assert_eq!(sun_component(255, 0.0), 4032);
        assert_eq!(sun_component(255, 1.0), 16320);
        assert_eq!(sun_component(0, 1.0), 0);
        assert_eq!(environment_component(255, 0.0), 0);
        assert_eq!(environment_component(255, 1.0), 16320);
        assert_eq!(environment_component(200, 1.0), 12800);
    }

    #[test]
    fn scene_light_has_sun_in_x_environment_in_z_and_y_to_zero() {
        let c = file(&[
            (SLOT_SUN, 255),
            (SLOT_SUN + 1, 255),
            (SLOT_SUN + 2, 255),
            (SLOT_ENVIRONMENT, 255),
            (SLOT_ENVIRONMENT + 1, 255),
            (SLOT_ENVIRONMENT + 2, 200),
            (SLOT_ANGLE, 0),
        ]);
        let l = scene_light(&c, 1.0).unwrap();
        assert_eq!(l.red, [16320, 0, 16320]);
        assert_eq!(l.green, [16320, 0, 16320]);
        assert_eq!(l.blue, [16320, 0, 12800]);
        assert_eq!(
            track_light(&c).unwrap().sun,
            Rgb {
                r: 255,
                g: 255,
                b: 255
            }
        );
        let night = scene_light(&c, 0.0).unwrap();
        assert_eq!(night.red, [4032, 0, 0]);
    }

    #[test]
    fn sun_angle_goes_from_0_180_degrees_during_day() {
        const SPAWN: i32 = 21_600; // 06:00
        const SUNSET: i32 = 79_200; // 22:00
        assert_eq!(sun_angle(SPAWN, SPAWN, SUNSET), 0);
        assert_eq!(sun_angle(50_400, SPAWN, SUNSET), 0x400);
        assert_eq!(sun_angle(SUNSET, SPAWN, SUNSET), 0x800);
        let night = sun_angle(3_600, SPAWN, SUNSET);
        assert!(night > 0x800 && night < 0x1000, "3:00 gave {night:#x}");
    }

    #[test]
    fn sun_vector_to_middle_day_points_to_top_in_our_world() {
        assert_eq!(sun_vector(50_400, 21_600, 79_200, 0), [0, 3000, 0]);
        assert_eq!(sun_vector(21_600, 21_600, 79_200, 0), [-3000, 0, 0]);
        assert_eq!(sun_vector(79_200, 21_600, 79_200, 0), [3000, 0, 0]);
    }
}
