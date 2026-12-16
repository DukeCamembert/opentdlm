//! Collision damage on the car body.
//!
//! | function | address | what it does |
//! |---|---|---|
//! | `FUN_0047bc20` | `0x47bc20` | damage of a hit: the zone of the point, `body+0x11d` and the sum
//! in the zone `body+0x1fc + zone·4` |
//! | `FUN_00479c30` | `0x479c30` | deformation: vertex displacements of the 8 groups from the zones
//! |
//! | `FUN_0041dba0` | `0x41dba0` | the 8 vertex groups of the model |

/// Number of damage zones (`body+0x1fc..0x228`).
pub const ZONES: usize = 12;
/// Number of vertex groups (`model+0xfc..0x118`).
pub const GROUPS: usize = 8;

/// `(DAT_006eac28 == 1 && DAT_006eae10 == 1) || DAT_006ea98c ∈ {1, 2}`.
pub fn damage_on(pits_on: bool, pro: bool, session_kind: i32) -> bool {
    (pits_on && pro) || session_kind == 1 || session_kind == 2
}

/// The zone of point `p` (in the car frame) in the box `[x min, x max, y min, y max, z min, z
/// max]`.
pub fn zone(box_: [i16; 6], p: [i32; 3]) -> usize {
    let quarter = |a: i16, b: i16| (a.wrapping_mul(3).wrapping_add(b) as i32) >> 2;
    let mut z = usize::from(p[0] < 0);
    if p[1] < quarter(box_[3], box_[2]) {
        z += 2;
    }
    if quarter(box_[5], box_[4]) < p[2] {
        z += 8;
    } else if quarter(box_[4], box_[5]) < p[2] {
        z += 4;
    }
    z
}

/// The parts of `body+0x11d` set by a strong hit in a zone.
pub fn zone_pieces(z: usize) -> u8 {
    let bit = 1u32 << z;
    let mut p = 0u8;
    if bit & 0x300 != 0 {
        p |= 4;
    }
    if bit & 3 != 0 {
        p |= 2;
    }
    if z == 5 {
        p |= 8;
    }
    if z == 4 {
        p |= 0x10;
    }
    p
}

/// `FUN_0047bc20` (without the mode guard, see [`damage_on`]): adds the damage of a hit of `force`
/// at point `p`. Returns `true` if the zones changed.
pub fn apply_damage(
    zones: &mut [i32; ZONES],
    pieces: &mut u8,
    box_: [i16; 6],
    p: [i32; 3],
    force: i32,
) -> Option<bool> {
    if force <= 0x1d {
        return None;
    }
    let mut f = force - 0x1e;
    let z = zone(box_, p);
    let mut left = false;
    if f > 0x32 {
        let new = zone_pieces(z);
        if new != 0 {
            *pieces |= new;
            left = true;
        }
    }
    f = f.min(100);
    if zones[z] < f {
        zones[z] = ((zones[z] + f * 3) >> 2) as i8 as i32;
    }
    Some(left)
}

/// The 8 vertex groups of a model (`FUN_0041dba0`): the index list in group order, with the start
/// and count of each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VertexGroups {
    /// `model+0xf8`: the vertex indices, group 0 first.
    pub list: Vec<u32>,
    /// `model+0xfc + g·4`.
    pub start: [usize; GROUPS],
    /// `model+0x11c + g·4`.
    pub count: [usize; GROUPS],
}

/// The group of a vertex (`x`, `z`) with the model limits `[x min, x max]` and `[z min, z max]`.
pub fn vertex_group(x: i16, z: i16, lim_x: [i16; 2], lim_z: [i16; 2]) -> Option<usize> {
    let lx = lim_x[1].wrapping_sub(lim_x[0]) as f32;
    let lz = lim_z[1].wrapping_sub(lim_z[0]) as f32;
    let fx = (lx / 2.0 + x as f32) / lx;
    let fz = || (lz / 2.0 + z as f32) / lz;
    if fx > 0.79 {
        let fz = fz();
        Some(if fz < 0.38 { 5 } else if fz < 0.62 { 3 } else { 0 })
    } else if fx <= 0.21 {
        let fz = fz();
        Some(if fz < 0.38 { 7 } else if fz < 0.62 { 4 } else { 2 })
    } else {
        let fz = fz();
        if fz < 0.24 {
            Some(6)
        } else if fz > 0.92 {
            Some(1)
        } else {
            None
        }
    }
}

/// `FUN_0041dba0`: the groups of all the vertices (`[x, y, z]`, model units).
pub fn vertex_groups(vertices: &[[i16; 3]], lim_x: [i16; 2], lim_z: [i16; 2]) -> VertexGroups {
    let group: Vec<Option<usize>> = vertices
        .iter()
        .map(|v| vertex_group(v[0], v[2], lim_x, lim_z))
        .collect();
    let mut g = VertexGroups::default();
    for k in 0..GROUPS {
        g.start[k] = g.list.len();
        for (i, gi) in group.iter().enumerate() {
            if *gi == Some(k) {
                g.list.push(i as u32);
            }
        }
        g.count[k] = g.list.len() - g.start[k];
    }
    g
}

/// `FUN_00479c30`: the displacement `[dx, 0, dz]` of each vertex (0 for those in no group) for the
/// given zones.
pub fn displacements(groups: &VertexGroups, zones: &[i32; ZONES], n: usize) -> Vec<[i32; 3]> {
    let z = zones;
    // (axis, sign, s) of each group.
    let table: [(usize, f32, i32); GROUPS] = [
        (0, -1.0, z[10] + z[8]),
        (2, -1.0, (z[10] + z[8] + z[9] + z[11]) >> 1),
        (0, 1.0, z[11] + z[9]),
        (0, -1.0, z[6] + z[4]),
        (0, 1.0, z[7] + z[5]),
        (0, -1.0, z[2] + z[0]),
        (2, 1.0, (z[2] + z[0] + z[1] + z[3]) >> 1),
        (0, 1.0, z[3] + z[1]),
    ];
    let mut d = vec![[0i32; 3]; n];
    for (g, (axis, sign, s)) in table.into_iter().enumerate() {
        let scale = s as f32 * 0.025f32;
        for k in groups.start[g]..groups.start[g] + groups.count[g] {
            let r = ((k as i32).wrapping_mul(0x25)).rem_euclid(31);
            let v = (sign * (r as f32 * scale)) as f64;
            let mut o = [0i32; 3];
            o[axis] = v.floor() as i32;
            if let Some(i) = groups.list.get(k).map(|&i| i as usize) {
                if i < n {
                    d[i] = o;
                }
            }
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX_: [i16; 6] = [-156, 156, -49, 84, -318, 439];

    #[test]
    fn mode_turns_on_damage() {
        assert!(damage_on(true, true, 0));
        assert!(!damage_on(true, false, 0));
        assert!(damage_on(false, false, 1));
        assert!(damage_on(false, false, 2));
        assert!(!damage_on(false, false, 5));
    }

    #[test]
    fn box_zones() {
        assert_eq!(zone(BOX_, [10, 60, 300]), 8);
        assert_eq!(zone(BOX_, [-10, 0, 300]), 8 + 2 + 1);
        assert_eq!(zone(BOX_, [10, 0, 0]), 4 + 2);
        assert_eq!(zone(BOX_, [-10, 60, -200]), 1);
    }

    #[test]
    fn damage_sum_in_zone_is_part_pieces_only_in_strong() {
        let mut zones = [0; ZONES];
        let mut pieces = 0;
        assert_eq!(apply_damage(&mut zones, &mut pieces, BOX_, [10, 60, 300], 0x1d), None);
        assert_eq!(apply_damage(&mut zones, &mut pieces, BOX_, [10, 60, 300], 60), Some(false));
        assert_eq!((zones[8], pieces), (22, 0));
        apply_damage(&mut zones, &mut pieces, BOX_, [10, 60, 300], 40);
        assert_eq!(zones[8], 22);
        assert_eq!(apply_damage(&mut zones, &mut pieces, BOX_, [10, 60, 300], 200), Some(true));
        assert_eq!((zones[8], pieces), (80, 4));
        assert_eq!(zone_pieces(0), 2);
        assert_eq!(zone_pieces(5), 8);
        assert_eq!(zone_pieces(4), 0x10);
        assert_eq!(zone_pieces(6), 0);
    }

    #[test]
    fn vertex_groups_check() {
        let lx = [-100, 100];
        let lz = [-200, 200];
        assert_eq!(vertex_group(90, 190, lx, lz), Some(0));
        assert_eq!(vertex_group(90, 0, lx, lz), Some(3));
        assert_eq!(vertex_group(90, -190, lx, lz), Some(5));
        assert_eq!(vertex_group(-90, 190, lx, lz), Some(2));
        assert_eq!(vertex_group(-90, 0, lx, lz), Some(4));
        assert_eq!(vertex_group(-90, -190, lx, lz), Some(7));
        assert_eq!(vertex_group(0, 190, lx, lz), Some(1));
        assert_eq!(vertex_group(0, -190, lx, lz), Some(6));
        assert_eq!(vertex_group(0, 0, lx, lz), None);
        let g = vertex_groups(&[[0, 0, 0], [90, 0, 190], [0, 0, 190], [91, 0, 191]], lx, lz);
        assert_eq!(g.list, vec![1, 3, 2]);
        assert_eq!(g.start[..3], [0, 2, 3]);
        assert_eq!(g.count[..3], [2, 1, 0]);
    }

    #[test]
    fn deformation_dents_to_inside() {
        let g = vertex_groups(&[[90, 0, 190], [90, 0, 190], [0, 0, 190]], [-100, 100], [-200, 200]);
        let mut zones = [0; ZONES];
        assert!(displacements(&g, &zones, 3).iter().all(|d| *d == [0; 3]));
        zones[8] = 80;
        let d = displacements(&g, &zones, 3);
        assert_eq!(d[0], [0, 0, 0]);
        assert_eq!(d[1], [-12, 0, 0]);
        assert_eq!(d[2], [0, 0, -12]);
    }
}
