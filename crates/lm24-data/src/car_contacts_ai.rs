//! The wheel contacts of the AI (`CarUpdateBodyAi`, `0x430760`): the local velocity on entry and,
//! per wheel, the height, the material and `wheel+0x24`, from the contact found by the probe. It
//! feeds [`crate::car_body_ai::InputAi`].
//!
//! It differs from the player's: the AI compares the raw face normal, without rotating it by the
//! matrix.

use crate::car_wheel_height::MaterialFields;
use crate::car_sim::world_to_local;

/// What the probe of a wheel found: the point (`DAT_006c98c8/cc/d0`, in `pos >> 6`), the `i16` at
/// `+6` of the face and the material.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContactAi {
    pub point: [i32; 3],
    pub face_6: i16,
    pub material: i8,
}

/// The contact inputs.
#[derive(Debug, Clone, Copy)]
pub struct ContactInput<'a> {
    /// In the original's order: `+0x2780`, `+0x2778`, `+0x2790`, `+0x2788` (`None` = face 0).
    pub contacts: [Option<ContactAi>; 4],
    /// `*(i16*)(node + 0x134)` of nodes `+0x2768`, `+0x276c`, `+0x2770`, `+0x2774`.
    pub r134: [i32; 4],
    /// `car+0xa4` (the matrix) and `car+0x18/1c/20`.
    pub matrix: &'a [i16; 9],
    pub pos: [i32; 3],
    /// `car+0x262c` (from the previous step).
    pub c_262c: i32,
    /// `car+0x25e8/25ec/25f0/25f4`.
    pub c_25e8: [i32; 4],
    /// `car+0x20f4 + car+0x20ec` and `car+0x20fc`: the front axle.
    pub center_front: i32,
    pub c_20fc: i32,
    /// `car+0x20f8 + car+0x20f0` and `car+0x2100`: the rear axle.
    pub center_behind: i32,
    pub c_2100: i32,
    /// Rows `0x4bcf80` (roughness) and `0x4bcf94` (threshold) by material.
    pub table: &'a [MaterialFields],
}

/// The output: heights, materials (in contact order) and `+0x24` of nodes `+0x2768/276c/2770/2774`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContactOutput {
    pub heights: [i32; 4],
    pub materials: [i32; 4],
    pub r24: [i32; 4],
}

/// The local velocity `Mᵀ·v` with the `x`/`z` of `Mᵀ·(0, −0x83, 0)` added, and the `y` of that
/// vector.
pub fn input_speed(matrix: &[i16; 9], vel: [i32; 3]) -> ([i32; 3], i32) {
    let v = world_to_local(matrix, vel);
    let g = world_to_local(matrix, [0, -0x83, 0]);
    (
        [v[0].wrapping_add(g[0]), v[1], v[2].wrapping_add(g[2])],
        g[1],
    )
}

/// One wheel: `(height, material, node+0x24)`.
fn wheel(e: &ContactInput, k: usize, r134: i32, lo: i32, hi: i32) -> (i32, i32, i32) {
    let Some(c) = e.contacts[k] else {
        return (0x7fff, 0, lo);
    };
    let d = [
        c.point[0].wrapping_mul(0x40).wrapping_sub(e.pos[0]),
        c.point[1].wrapping_mul(0x40).wrapping_sub(e.pos[1]),
        c.point[2].wrapping_mul(0x40).wrapping_sub(e.pos[2]),
    ];
    let y = world_to_local(e.matrix, d)[1];
    let v = r134.wrapping_add(y >> 6);
    let mut alt = hi.wrapping_sub(r134).wrapping_mul(0x40).wrapping_sub(y);
    let mut r24 = if v < lo {
        lo
    } else if v <= hi {
        v
    } else {
        hi
    };
    let mat = i32::from(c.material);
    let line = usize::try_from(mat)
        .ok()
        .and_then(|m| e.table.get(m))
        .copied()
        .unwrap_or_default();
    let f8 = if mat == 9 || mat == 1 {
        (e.c_262c.wrapping_abs() >> 4).wrapping_add(0x80)
    } else if mat == 0xb {
        (e.c_262c.wrapping_abs() >> 5).wrapping_add(0x80)
    } else {
        line.roughness
    };
    if f8 != 0 {
        let mut f100 = f8.wrapping_mul(2).wrapping_sub(1) & e.pos[2].wrapping_add(e.pos[0]);
        if f8 < f100 {
            f100 = f8.wrapping_mul(2).wrapping_sub(f100);
        }
        alt = alt.wrapping_sub(f100);
        r24 = r24.wrapping_sub(f100 >> 6);
    }
    if i32::from(c.face_6).wrapping_neg() < line.threshold {
        alt = e.c_25e8[k].max(alt);
    }
    (alt, mat, r24)
}

/// The four wheels.
pub fn contacts_ai(e: &ContactInput) -> ContactOutput {
    let (lo_f, hi_f) = (
        e.center_front.wrapping_sub(e.c_20fc),
        e.center_front.wrapping_add(e.c_20fc),
    );
    let (lo_t, hi_t) = (
        e.center_behind.wrapping_sub(e.c_2100),
        e.center_behind.wrapping_add(e.c_2100),
    );
    // (contact, `+0x134` of the node, node that receives `+0x24`, limits)
    let wheels = [
        (0, e.r134[1], 0, lo_f, hi_f),
        (1, e.r134[1], 1, lo_f, hi_f),
        (2, e.r134[3], 2, lo_t, hi_t),
        (3, e.r134[3], 3, lo_t, hi_t),
    ];
    let mut s = ContactOutput::default();
    for (k, r134, node, lo, hi) in wheels {
        let (a, m, r24) = wheel(e, k, r134, lo, hi);
        s.heights[k] = a;
        s.materials[k] = m;
        s.r24[node] = r24;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    fn table() -> Vec<MaterialFields> {
        vec![
            MaterialFields {
                wf: 0,
                roughness: 0,
                threshold: 3000,
            },
            MaterialFields {
                wf: 0,
                roughness: 0,
                threshold: 0,
            },
            MaterialFields {
                wf: 0,
                roughness: 0x10,
                threshold: 0,
            },
        ]
    }

    fn input<'a>(t: &'a [MaterialFields]) -> ContactInput<'a> {
        ContactInput {
            contacts: [None; 4],
            r134: [7, 10, 7, 20],
            matrix: &ID,
            pos: [0; 3],
            c_262c: 0,
            c_25e8: [0; 4],
            center_front: 100,
            c_20fc: 50,
            center_behind: 200,
            c_2100: 40,
            table: t,
        }
    }

    #[test]
    fn without_contact_stays_in_low_limit() {
        let t = table();
        let s = contacts_ai(&input(&t));
        assert_eq!(s.heights, [0x7fff; 4]);
        assert_eq!(s.materials, [0; 4]);
        assert_eq!(s.r24, [50, 50, 160, 160]);
    }

    #[test]
    fn height_comes_from_y_location_and_from_roughness() {
        let t = table();
        let mut e = input(&t);
        e.contacts[0] = Some(ContactAi {
            point: [0, 0x40, 0],
            face_6: -0x1000,
            material: 1,
        });
        let s = contacts_ai(&e);
        assert_eq!(s.r24[0], 74);
        assert_eq!(s.heights[0], (150 - 10) * 0x40 - 0x1000);
        assert_eq!(s.materials[0], 1);
        e.contacts[0] = Some(ContactAi {
            point: [0, 0x40, 0],
            face_6: -0x1000,
            material: 2,
        });
        e.pos = [0x1f, 0, 0];
        let y = world_to_local(&ID, [-0x1f, 0x1000, 0])[1];
        let s = contacts_ai(&e);
        assert_eq!(s.heights[0], (150 - 10) * 0x40 - y - 1);
    }

    #[test]
    fn tilted_face_guard_previous_height() {
        let t = table();
        let mut e = input(&t);
        e.contacts[1] = Some(ContactAi {
            point: [0, 0x40, 0],
            face_6: -100,
            material: 0,
        });
        e.c_25e8 = [0, 99_999, 0, 0];
        let s = contacts_ai(&e);
        assert_eq!(s.heights[1], 99_999);
        e.c_25e8 = [0, -99_999, 0, 0];
        let s = contacts_ai(&e);
        assert_eq!(s.heights[1], (150 - 10) * 0x40 - 0x1000);
    }

    #[test]
    fn axis_of_behind_uses_134_2774() {
        let t = table();
        let mut e = input(&t);
        e.contacts[2] = Some(ContactAi {
            point: [0, 0, 0],
            face_6: -0x1000,
            material: 1,
        });
        let s = contacts_ai(&e);
        assert_eq!(s.r24[2], 160);
        assert_eq!(s.heights[2], (240 - 20) * 0x40);
    }

    #[test]
    fn input_sum_rotated_gravity_speed() {
        let (v, g) = input_speed(&ID, [10, 20, 30]);
        assert_eq!((v, g), ([10, 20, 30], -0x83));
    }
}
