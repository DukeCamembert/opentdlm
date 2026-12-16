//! Collision detection of a car against the track mesh, as pure functions: `FUN_004434f0`,
//! `FUN_00445360`, `FUN_00444050` and the parts of `FUN_00474f60` that prepare the contacts.


/// `DAT_004a7900[i] = 1 << i`, i = 0..15. Negative side = bits 0..7, positive side = bits 8..15.
pub const SIDE_TABLE: [u32; 16] = {
    let mut t = [0u32; 16];
    let mut i = 0;
    while i < 16 {
        t[i] = 1 << i;
        i += 1;
    }
    t
};

/// Local limits: `[b0=minx, a4=maxx, b4=miny, a8=maxy, b8=minz, ac=maxz]`.
pub type Limits = [i32; 6];

/// `FUN_004434f0`: widens the box by the local displacement of the step. Per axis: `d < 1` => `max
/// -= d`, otherwise `min -= d`.
pub fn swept_box(limits: Limits, delta_loc: [i32; 3]) -> Limits {
    let mut r = limits;
    for axis in 0..3 {
        let d = delta_loc[axis];
        if d < 1 {
            r[axis * 2 + 1] = r[axis * 2 + 1].wrapping_sub(d);
        } else {
            r[axis * 2] = r[axis * 2].wrapping_sub(d);
        }
    }
    r
}

/// Intersection of edge a->b with the plane `lim` on one axis, returning the whole point.
fn intersection(a: [i32; 3], b: [i32; 3], axis: usize, lim: i32) -> [i32; 3] {
    let den = a[axis].wrapping_sub(b[axis]);
    let num = a[axis].wrapping_sub(lim).wrapping_mul(0x1000);
    let t = if den == 0 {
        0
    } else {
        let q = num.wrapping_div(den);
        let rest = num.wrapping_rem(den);
        q.wrapping_add(rest >> 31)
    };
    let mut p = [0i32; 3];
    for k in 0..3 {
        p[k] = a[k].wrapping_sub(a[k].wrapping_sub(b[k]).wrapping_mul(t) >> 12);
    }
    p
}

/// A Sutherland-Hodgman clip against a half-space of the axis. `minimum`: inside = `v >= lim`;
/// otherwise inside = `v <= lim`.
fn crop_semi(verts: &[[i32; 3]], axis: usize, lim: i32, minimum: bool) -> Vec<[i32; 3]> {
    let inside = |p: &[i32; 3]| {
        if minimum {
            p[axis] >= lim
        } else {
            p[axis] <= lim
        }
    };
    let mut out = Vec::with_capacity(verts.len() + 2);
    let Some(&last) = verts.last() else {
        return out;
    };
    let mut ant = last;
    for &cur in verts {
        let d_cur = inside(&cur);
        let d_ant = inside(&ant);
        if d_cur {
            if !d_ant {
                out.push(intersection(ant, cur, axis, lim));
            }
            out.push(cur);
        } else if d_ant {
            out.push(intersection(ant, cur, axis, lim));
        }
        ant = cur;
    }
    out
}

/// `FUN_00444050` step (2): clips the polygon by the x, y, z slabs. Returns empty if `< 3` vertices
/// remain (no contact).
pub fn crop_polygon(verts: &[[i32; 3]], limits: Limits) -> Vec<[i32; 3]> {
    let mut v = verts.to_vec();
    for axis in 0..3 {
        v = crop_semi(&v, axis, limits[axis * 2], true);
        v = crop_semi(&v, axis, limits[axis * 2 + 1], false);
        if v.len() < 3 {
            return Vec::new();
        }
    }
    v
}

/// `FUN_00445360` step (1): the mask. `dist<-3` => `|= table[i]`; `dist>3` => `|= table[i+8]`.
pub fn corner_side(dist: [i32; 8], table: [u32; 16]) -> u32 {
    let mut m = 0u32;
    for (i, &d) in dist.iter().enumerate() {
        if d < -3 {
            m |= table[i];
        } else if d > 3 {
            m |= table[i + 8];
        }
    }
    m
}

/// Result of `go_down_children`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Descent {
    /// All the corners on the negative side: goes down into `c1`, `c0`.
    Negative,
    /// All on the positive side: goes down into `c2`, `c0`.
    Positive,
    /// The plane crosses the box: SAT test.
    Sat,
}

/// `FUN_00445360` step (2): decides the descent by the mask (negative tested first).
pub fn go_down_children(mask: u32) -> Descent {
    if mask & 0xff == 0xff {
        Descent::Negative
    } else if mask & 0xff00 == 0xff00 {
        Descent::Positive
    } else {
        Descent::Sat
    }
}

/// The `side` recomputed from the 8 corners (pre-step of `FUN_00474f60`).
#[must_use]
pub fn side_by_corners(dist: [i32; 8]) -> (u8, i32) {
    let maximum = dist.iter().copied().max().unwrap_or(0);
    let minimum = dist.iter().copied().min().unwrap_or(0);
    let band = crate::car_contacts::CONTACT_BAND;
    if maximum <= band {
        (1, maximum.wrapping_neg())
    } else if minimum < -band {
        (0, 0)
    } else {
        (0xff, minimum)
    }
}

/// `prof[i]` of the corner cut of `FUN_00474f60` ([`crate::car_contacts::corner_cuts`]): the
/// distances of the 8 corners as the loop leaves them.
#[must_use]
pub fn depths_per_side(side: u8, dist: [i32; 8]) -> Option<[i64; 8]> {
    match side {
        1 | 0xff => Some(dist.map(i64::from)),
        _ => None,
    }
}

/// The depth and the normal of a contact on a face (`side` 1 or `0xff`; `FUN_00474f60`).
#[must_use]
pub fn face_depth(side: u8, dist: [i32; 8], n: [i16; 3]) -> Option<([i32; 3], i32)> {
    match side {
        1 => {
            let maximum = dist.iter().copied().max()?;
            Some((n.map(|c| -i32::from(c)), maximum.wrapping_add(4).wrapping_neg()))
        }
        0xff => {
            let minimum = dist.iter().copied().min()?;
            Some((n.map(i32::from), minimum.wrapping_sub(4)))
        }
        _ => None,
    }
}

/// The 8 corners of the object's box, rotated (`FUN_00474f60`: with the previous matrix `car+0xcc`,
/// and in `0x4761d1` with the current one).
#[must_use]
pub fn rotated_box_corners(box_: [i16; 6], m: &[i16; 9]) -> [[i32; 3]; 8] {
    std::array::from_fn(|i| {
        let l: [i32; 3] = std::array::from_fn(|k| i32::from(box_[2 * k + ((i >> k) & 1)]));
        std::array::from_fn(|k| {
            (0..3).fold(0i32, |s, j| s.wrapping_add(l[j].wrapping_mul(i32::from(m[3 * k + j]))))
                >> 12
        })
    })
}

/// The reference vertex of `side` (`FUN_00474f60`), chosen among the node vertices already relative
/// to the car.
#[must_use]
pub fn reference_vertex(vertices: &[[i32; 3]]) -> Option<[i32; 3]> {
    let l1 = |v: &[i32; 3]| v.iter().fold(0i32, |s, c| s.wrapping_add(c.wrapping_abs()));
    let mut best = *vertices.first()?;
    let mut n = l1(&best);
    if n <= 1000 {
        return Some(best);
    }
    for v in vertices {
        let d = l1(v);
        if d < 1000 {
            return Some(*v);
        }
        if d < n {
            best = *v;
            n = d;
        }
    }
    Some(best)
}

/// The distances of the 8 corners to the node plane: `((corner − r) · n) >> 12`, summed before the
/// `>> 12`.
#[must_use]
pub fn distances_to_plane(corners: &[[i32; 3]; 8], r: [i32; 3], n: [i16; 3]) -> [i32; 8] {
    corners.map(|c| {
        (0..3).fold(0i32, |s, k| {
            s.wrapping_add(c[k].wrapping_sub(r[k]).wrapping_mul(i32::from(n[k])))
        }) >> 12
    })
}

/// The division of `FUN_00474f60` in the interpolations: `x / y + ((x % y) >> 31)` (truncated, and
/// −1 if the remainder is negative).
fn game_div(x: i32, y: i32) -> i32 {
    if y == 0 {
        return 0;
    }
    x.wrapping_div(y) + if x.wrapping_rem(y) < 0 { -1 } else { 0 }
}

fn scale_shift(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).fold(0i32, |s, k| s.wrapping_add(a[k].wrapping_mul(b[k]))) >> 12
}

/// The 12 edges of the box in the order of the loops of `FUN_00474f60`: `(i, i+4)` with `i < 4`,
/// `(i, i+1)` with `i` even, `(i, i+2)` with `i ∈ {0, 1, 4, 5}`.
const BOX_EDGES: [(usize, usize); 12] = [
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
];

/// The result of the `side == 0` branch of [`edge_against_edge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeAgainstEdge {
    /// The new normal `N` (Q12, turned to the side of `m`).
    pub normal: [i32; 3],
    /// The distance (the one that goes to `0xa18b44`): `< 0` ⇒ responds.
    pub distance: i32,
    /// `s = (m · N) >> 12`, already positive.
    pub n_ref: i32,
    /// The two corners of the box edge that crosses the plane.
    pub corners: (usize, usize),
    /// The distances of those two corners to the node plane (for the arm).
    pub d_corners: (i32, i32),
}

/// The `side == 0` branch of `FUN_00474f60`: an edge of the node against an edge of the box.
#[must_use]
pub fn edge_against_edge(
    polygon: &[[i32; 3]],
    n: [i16; 3],
    ant_corners: &[[i32; 3]; 8],
    pos_ant: [i32; 3],
    corners: &[[i32; 3]; 8],
    pos: [i32; 3],
) -> Result<EdgeAgainstEdge, [i32; 3]> {
    use crate::car_contacts::{clamp_i16, normalize_q12};
    let k = polygon.len();
    let Some(&v0) = polygon.first() else {
        return Err([0; 3]);
    };
    let nn = n.map(i32::from);
    let rel = |c: [i32; 3], p: [i32; 3], v: [i32; 3]| -> [i32; 3] {
        std::array::from_fn(|j| c[j].wrapping_add(p[j]).wrapping_sub(v[j]))
    };
    let d_ant: [i32; 8] = std::array::from_fn(|i| scale_shift(rel(ant_corners[i], pos_ant, v0), nn));
    // Step 1: the node edge.
    let mut best: Option<(i32, [i32; 3], [i32; 3], usize)> = None;
    for c in 0..k {
        let vp = polygon[(c + k - 1) % k];
        let vc = polygon[c];
        let e = normalize_q12(std::array::from_fn(|j| vc[j].wrapping_sub(vp[j])));
        let m = [
            clamp_i16((nn[2].wrapping_mul(e[1]).wrapping_sub(nn[1].wrapping_mul(e[2]))) >> 12),
            clamp_i16((nn[0].wrapping_mul(e[2]).wrapping_sub(nn[2].wrapping_mul(e[0]))) >> 12),
            clamp_i16((nn[1].wrapping_mul(e[0]).wrapping_sub(nn[0].wrapping_mul(e[1]))) >> 12),
        ];
        let a: [i32; 8] = std::array::from_fn(|i| {
            scale_shift(rel(ant_corners[i], pos_ant, vc), m).wrapping_sub(4)
        });
        let mut minimum = 0x7fff_ffff_i32;
        for (idx, &(i, j)) in BOX_EDGES.iter().enumerate() {
            let (di, dj) = (d_ant[i], d_ant[j]);
            if (dj >= 0) == (di >= 0) {
                continue;
            }
            let from = a[j].wrapping_sub(a[i]);
            // Loops (i, i+4) and (i, i+1) divide by `d_i − d_j` if `d_i < d_j`; loop (i, i+2), if
            // `d_i > d_j`; otherwise by the opposite.
            let first = if idx < 8 { di < dj } else { di > dj };
            let q = if first {
                a[i].wrapping_add(game_div(from.wrapping_mul(di), di.wrapping_sub(dj)))
            } else {
                game_div(di.wrapping_neg().wrapping_mul(from), dj.wrapping_sub(di))
                    .wrapping_add(a[i])
            };
            minimum = minimum.min(q);
        }
        if minimum != 0x7fff_ffff && best.map_or(true, |(b, ..)| b < minimum) {
            best = Some((minimum, m, e, c));
        }
    }
    let Some((_, m, e, sel)) = best else {
        return Err([0; 3]);
    };
    // Step 2: the current corners against that edge.
    let vs = polygon[sel];
    let mut d = [0i32; 8];
    let mut a = [0i32; 8];
    for i in 0..8 {
        let p = rel(corners[i], pos, vs);
        d[i] = scale_shift(p, nn);
        a[i] = scale_shift(p, m).wrapping_sub(4);
    }
    let mut distance = 0x7fff_ffff_i32;
    let mut pair = (0, 0);
    for &(i, j) in &BOX_EDGES {
        if (d[j] >= 0) == (d[i] >= 0) {
            continue;
        }
        let q = a[i].wrapping_add(game_div(
            a[j].wrapping_sub(a[i]).wrapping_mul(d[i]),
            d[i].wrapping_sub(d[j]),
        ));
        if q < distance {
            distance = q;
            pair = (i, j);
        }
    }
    if distance == 0x7fff_ffff {
        return Err(m);
    }
    let b: [i32; 3] = std::array::from_fn(|j| corners[pair.0][j].wrapping_sub(corners[pair.1][j]));
    let mut normal = normalize_q12([
        clamp_i16((e[1].wrapping_mul(b[2]).wrapping_sub(e[2].wrapping_mul(b[1]))) >> 12),
        clamp_i16((e[2].wrapping_mul(b[0]).wrapping_sub(b[2].wrapping_mul(e[0]))) >> 12),
        clamp_i16((b[1].wrapping_mul(e[0]).wrapping_sub(b[0].wrapping_mul(e[1]))) >> 12),
    ]);
    let mut n_ref = scale_shift(m, normal);
    if n_ref < 0 {
        normal = normal.map(i32::wrapping_neg);
        n_ref = n_ref.wrapping_neg();
    }
    Ok(EdgeAgainstEdge {
        normal,
        distance,
        n_ref,
        corners: pair,
        d_corners: (d[pair.0], d[pair.1]),
    })
}

/// The arm of the `side == 0` branch: the point of edge `(A, B)` of the object's box where it
/// crosses the node plane.
#[must_use]
pub fn edge_arm(box_: [i16; 6], r: &EdgeAgainstEdge) -> [i32; 3] {
    let corner = |c: usize| -> [i32; 3] {
        std::array::from_fn(|k| i32::from(box_[2 * k + ((c >> k) & 1)]))
    };
    let (a, b) = (corner(r.corners.0), corner(r.corners.1));
    let (from, db) = r.d_corners;
    std::array::from_fn(|k| {
        game_div(b[k].wrapping_sub(a[k]).wrapping_mul(from), from.wrapping_sub(db)).wrapping_add(a[k])
    })
}

/// The winning corner of a contact with `side` 1 or `0xff` (`FUN_00474f60`).
#[must_use]
pub fn winner_corner(side: u8, dist: [i32; 8]) -> Option<usize> {
    let mut c = 0;
    for i in 1..8 {
        let best = match side {
            1 => dist[i] > dist[c],
            0xff => dist[i] < dist[c],
            _ => return None,
        };
        if best {
            c = i;
        }
    }
    Some(c)
}

/// The arm of the contact (`[0x6c97dc + 12·i]`, car frame, in `u`) after the `side` block of
/// `FUN_00474f60`.
#[must_use]
pub fn contact_arm(
    detection_point: [i32; 3],
    flag: u8,
    side: u8,
    dist: [i32; 8],
    box_: [i16; 6],
) -> [i32; 3] {
    if flag == 0 {
        return detection_point;
    }
    match winner_corner(side, dist) {
        Some(c) => std::array::from_fn(|k| i32::from(box_[2 * k + ((c >> k) & 1)])),
        None => detection_point,
    }
}

/// A contact for the dependency pre-step of `FUN_00474f60`, with the data the loop reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactToDependency {
    /// The vertices of the node (faces) in `u`, absolute (local vertex + object position). Empty =
    /// no data: the contact is never dependent.
    pub vertices: Vec<[i32; 3]>,
    /// Origin of the plane of this node (the object position, `u`): the `Δpos` of a vertex `v` of
    /// another node is `v − origin`.
    pub origin: [i32; 3],
    /// Node normal (`+4/+6/+8`, i16 as i32) and `d` (`+0xa`).
    pub normal: [i32; 3],
    pub d: i32,
    /// `[0x6c978c]`: 0 = no side (does not count as `j`), 1, or 0xff (negative ⇒ negates the
    /// distance).
    pub side: u8,
    /// `[0x6c95b4]`: 1 = face.
    pub flag: u8,
}

/// Result of [`dependencies`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependencies {
    /// `DAT_006c95c4[i]`: bit `j` ⇒ all the vertices of `i` are `≥ −8` from the plane of `j`.
    pub mask_c4: Vec<u32>,
    /// `DAT_006c9604[j]`: bit `i` (the transpose of `mask_c4`).
    pub mask_04: Vec<u32>,
    /// `[0x6c9708] != 0` after the cancellations.
    pub live: Vec<bool>,
}

/// Distance of a vertex of `i` to the plane of `j`: `((Δpos · n_j) >> 12) − d_j`, negated if
/// `side[j] < 0` (0xff).
fn distance_to_plane(v: [i32; 3], j: &ContactToDependency) -> i32 {
    let delta = [0, 1, 2].map(|k| v[k].wrapping_sub(j.origin[k]));
    let dot = (0..3).fold(0i32, |s, k| {
        s.wrapping_add(delta[k].wrapping_mul(j.normal[k]))
    }) >> 12;
    let dist = dot.wrapping_sub(j.d);
    if (j.side as i8) < 0 {
        dist.wrapping_neg()
    } else {
        dist
    }
}

/// Pre-step of `FUN_00474f60`, part 1: the masks `(6c95c4, 6c9604)`, for each `i` and `j ≠ i` with
/// `side[j] != 0`.
#[must_use]
pub fn dependency_masks(c: &[ContactToDependency]) -> (Vec<u32>, Vec<u32>) {
    let n = c.len().min(MAX_CONTACTS);
    let mut c4 = vec![0u32; c.len()];
    let mut m04 = vec![0u32; c.len()];
    for i in 0..n {
        if c[i].vertices.is_empty() {
            continue;
        }
        for j in 0..n {
            if j == i || c[j].side == 0 {
                continue;
            }
            if c[i]
                .vertices
                .iter()
                .all(|&v| distance_to_plane(v, &c[j]) >= -8)
            {
                c4[i] |= 1 << j;
                m04[j] |= 1 << i;
            }
        }
    }
    (c4, m04)
}

/// Clears bit `k` in all the masks (`&= 4a7800[k]`, `4a7800[k] = !(1<<k)`).
fn clear_bit(c4: &mut [u32], m04: &mut [u32], k: usize) {
    for m in c4.iter_mut().chain(m04.iter_mut()) {
        *m &= !(1u32 << k);
    }
}

/// Pre-step of `FUN_00474f60`, part 2: the cancellations `[0x6c9708][k] = 0`, in the original's
/// order. `n_detection` = `[0x6c98bc]`.
#[must_use]
pub fn dependencies(c: &[ContactToDependency], n_detection: usize) -> Dependencies {
    let (mut c4, mut m04) = dependency_masks(c);
    let n = c.len().min(MAX_CONTACTS);
    let mut live = vec![true; c.len()];
    // (a)
    for k in n_detection..n {
        if (0..n_detection.min(n)).any(|d| live[d] && (1u32 << d) & c4[k] != 0) {
            live[k] = false;
        }
    }
    // (b) e (c)
    for require_face in [true, false] {
        loop {
            let mut changed = false;
            for i in 0..n {
                if !live[i] || (require_face && c[i].flag == 0) || (!m04[i] & c4[i]) != 0 {
                    continue;
                }
                for k in 0..n {
                    if live[k] && (1u32 << i) & c4[k] != 0 {
                        live[k] = false;
                        clear_bit(&mut c4, &mut m04, k);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }
    Dependencies {
        mask_c4: c4,
        mask_04: m04,
        live,
    }
}

#[cfg(test)]
mod dependency_tests {
    use super::*;

    fn plane(axis: usize, vertices: [[i32; 3]; 3]) -> ContactToDependency {
        let mut normal = [0; 3];
        normal[axis] = 4096;
        ContactToDependency {
            vertices: vertices.to_vec(),
            origin: [0; 3],
            normal,
            d: 0,
            side: 1,
            flag: 1,
        }
    }

    #[test]
    fn independent_two_stay_live_and_without_masks() {
        let a = plane(0, [[0, 0, -20], [0, 5, 5], [0, 5, 0]]);
        let b = plane(2, [[-20, 0, 0], [5, 5, 0], [5, 8, 0]]);
        let d = dependencies(&[a, b], 2);
        assert_eq!(d.mask_c4, vec![0, 0]);
        assert_eq!(d.mask_04, vec![0, 0]);
        assert_eq!(d.live, vec![true, true]);
    }

    #[test]
    fn dependent_two_one_is_cancelled() {
        let a = plane(0, [[0, 0, -20], [0, 10, 0], [0, 0, 10]]);
        let b = plane(2, [[5, 0, 0], [5, 10, 0], [15, 0, 0]]);
        let (c4, m04) = dependency_masks(&[a.clone(), b.clone()]);
        assert_eq!(c4, vec![0, 0b01]);
        assert_eq!(m04, vec![0b10, 0]);
        let d = dependencies(&[a, b], 2);
        assert_eq!(d.live, vec![true, false]);
        assert_eq!(d.mask_04, vec![0, 0]);
    }

    #[test]
    fn coplanar_depend_one_of_other_and_stays_first() {
        let a = plane(2, [[0, 0, 0], [10, 0, 0], [0, 10, 0]]);
        let b = plane(2, [[10, 0, 0], [10, 10, 0], [0, 10, 0]]);
        let d = dependencies(&[a, b], 2);
        assert_eq!(d.live, vec![true, false]);
    }

    #[test]
    fn chain_cancels_b_and_c_stays_free() {
        let a = plane(0, [[0, -20, -20], [0, 5, 5], [0, 5, 0]]);
        let b = plane(1, [[5, 0, -20], [5, 0, 5], [8, 0, 5]]);
        let c = plane(2, [[-20, 5, 0], [5, 5, 0], [5, 8, 0]]);
        let (c4, m04) = dependency_masks(&[a.clone(), b.clone(), c.clone()]);
        assert_eq!(c4, vec![0, 0b001, 0b010]);
        assert_eq!(m04, vec![0b010, 0b100, 0]);
        let d = dependencies(&[a, b, c], 3);
        assert_eq!(d.live, vec![true, false, true]);
        assert_eq!(d.mask_c4, vec![0, 0b001, 0]);
    }

    #[test]
    fn dependent_replay_of_one_detection_contact_is_cancelled() {
        let mut a = plane(0, [[0, 0, -20], [0, 10, 0], [0, 0, 10]]);
        a.flag = 0;
        let b = plane(2, [[5, 0, 0], [5, 10, 0], [15, 0, 0]]);
        let d = dependencies(&[a, b], 1);
        assert_eq!(d.live, vec![true, false]);
    }

    #[test]
    fn without_face_only_pass_c_cancels() {
        let mut a = plane(0, [[0, 0, -20], [0, 10, 0], [0, 0, 10]]);
        a.flag = 0;
        let b = plane(2, [[5, 0, 0], [5, 10, 0], [15, 0, 0]]);
        let d = dependencies(&[a, b], 2);
        assert_eq!(d.live, vec![true, false]);
    }

    #[test]
    fn side_ff_denies_distance_and_side_0_ignores_plane() {
        let mut a = plane(0, [[0, 0, 0], [0, 10, 0], [0, 0, 10]]);
        a.side = 0xff;
        let near = plane(2, [[5, 0, 0], [5, 10, 0], [5, 0, 5]]);
        let far = plane(2, [[12, 0, 0], [12, 10, 0], [12, 0, 5]]);
        assert_eq!(
            dependency_masks(&[a.clone(), near.clone()]).0[1],
            0b01
        );
        assert_eq!(dependency_masks(&[a.clone(), far]).0[1], 0);
        a.side = 0;
        assert_eq!(dependency_masks(&[a, near]).0[1], 0);
    }
}

//
// FUN_00452c40 / FUN_00453080 / FUN_00444050 (final branch) / contact record
//

use crate::car_contacts::normalize_q12;

/// `FUN_00452c40(out, a, b)`: Q12 cross product `a x b` (i32 with wrapping, arithmetic `>>`).
pub fn vector_product_q12(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [
        b[2].wrapping_mul(a[1])
            .wrapping_sub(b[1].wrapping_mul(a[2]))
            >> 12,
        a[2].wrapping_mul(b[0])
            .wrapping_sub(b[2].wrapping_mul(a[0]))
            >> 12,
        b[1].wrapping_mul(a[0])
            .wrapping_sub(b[0].wrapping_mul(a[1]))
            >> 12,
    ]
}

/// `FUN_00453080(out, v, M)`: local->world rotation; `m` = 9 i16 by rows `[m0..m8]`.
pub fn rotate_location_to_world(v: [i32; 3], m: [i16; 9]) -> [i32; 3] {
    let f = |i: usize| i32::from(m[i]);
    let line = |a: usize| {
        f(a).wrapping_mul(v[0])
            .wrapping_add(f(a + 1).wrapping_mul(v[1]))
            .wrapping_add(f(a + 2).wrapping_mul(v[2]))
            >> 12
    };
    [line(0), line(3), line(6)]
}

/// The constant `_DAT_0049c740` = float `0x39800000` = 2⁻¹².
pub const SCALE_2_12: f32 = 1.0 / 4096.0;

/// `FUN_00494cd0`: `floor` of a double to `i32`. A small negative gives `-1`.
pub fn floor(x: f64) -> i32 {
    x.floor() as i32
}

/// The values the final branch of `FUN_00444050` (`0x444dd0..0x44501e`) takes from edge `P → C` (P
/// = previous vertex, C = current).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EdgeTerms {
    /// `floor(((P−C) × (q−C)·2⁻¹²) · n · 2⁻¹²)` (`0x444ef2`), with the original's signs; `< 0` =
    /// `q` outside this edge.
    mixed: i32,
    /// `iVar16`: `floor((P−C)·(q−C)·2⁻¹²)`.
    ta: i32,
    /// `local_14` (`0x444f5e`): `floor((q−P)·2⁻¹²·(P−C))`.
    tb: i32,
    /// `iVar17` (`0x444fcd`): `floor((N−C)·(q−C)·2⁻¹²)`.
    tv: i32,
}

fn edge_terms(
    p: [i32; 3],
    c: [i32; 3],
    n_seg: [i32; 3],
    q: [i32; 3],
    nl: [i32; 3],
) -> EdgeTerms {
    let s = SCALE_2_12;
    let s64 = f64::from(s);
    let f = |x: i32| x as f32;
    let g = |x: f32| f64::from(x);
    let e = [0, 1, 2].map(|k| f(p[k].wrapping_sub(c[k])));
    let w = [0, 1, 2].map(|k| f(q[k].wrapping_sub(c[k])) * s);
    let dif = |a: f32, b: f32, c: f32, d: f32| (g(a) * g(b) - g(c) * g(d)) as f32;
    let tz = dif(e[1], w[0], e[0], w[1]);
    let ty = dif(e[0], w[2], w[0], e[2]);
    let tx = dif(e[2], w[1], e[1], w[2]);
    let n = nl.map(|v| g(f(v)));
    let mixed = floor((n[2] * g(tz) + n[1] * g(ty) + n[0] * g(tx)) * s64);
    let ta = floor(g(e[2]) * g(w[2]) + g(e[1]) * g(w[1]) + g(e[0]) * g(w[0]));
    let qp = [0, 1, 2].map(|k| g(f(q[k].wrapping_sub(p[k]))) * s64);
    let tb = floor(qp[2] * g(e[2]) + qp[1] * g(e[1]) + qp[0] * g(e[0]));
    let tv = floor(
        (0..3)
            .map(|k| {
                (f64::from(n_seg[k]) - f64::from(c[k])) * f64::from(q[k].wrapping_sub(c[k]))
            })
            .sum::<f64>()
            * s64,
    );
    EdgeTerms { mixed, ta, tb, tv }
}

fn minus(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [0, 1, 2].map(|k| a[k].wrapping_sub(b[k]))
}

/// Result of the final branch of `FUN_00444050`. The record's `flag`: face = 1, edge/vertex = 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contact {
    /// `normal` = the node's 3 i16; `point` = `q`.
    Face {
        node_normal: [i16; 3],
        point: [i32; 3],
    },
    /// `point` = foot of the perpendicular; `normal` = rotate(normalise(cross(point-A, nl))).
    Edge { point: [i32; 3], normal: [i32; 3] },
    /// `normal` = rotate(normalise(vertex - a_ref)); `point` = the vertex.
    Vertex { normal: [i32; 3], point: [i32; 3] },
}

impl Contact {
    /// Value of `[0x6c95b4+n]`: 1 only on the face.
    pub fn flag_face(&self) -> u8 {
        u8::from(matches!(self, Contact::Face { .. }))
    }
}

/// `FUN_00444050` steps (3)-(4): point `q` on the plane and the edge tests. `polygon` is already
/// clipped (`crop_polygon`), in car axes.
pub fn contact_in_polygon(
    polygon: &[[i32; 3]],
    nl: [i32; 3],
    delta_loc: [i32; 3],
    node_normal: [i16; 3],
    _a_ref: [i32; 3],
    m_world: [i16; 9],
    orientation: i32,
) -> Option<Contact> {
    let n = polygon.len();
    if n < 3 {
        return None;
    }
    let p0 = polygon[0];
    let sum = [0, 1, 2].map(|k| p0[k].wrapping_add(delta_loc[k]));
    let d0 = (0..3).fold(0i32, |s, k| s.wrapping_add(sum[k].wrapping_mul(nl[k]))) >> 12;
    let q = nl.map(|c| c.wrapping_mul(d0) >> 12);
    // The original's order: C = current vertex k = 0..n-1, P = previous; edges (n-1→0), (0→1), …
    for k in 0..n {
        let i = (k + n - 1) % n;
        let a = polygon[i];
        let b = polygon[k];
        let next = polygon[(k + 1) % n];
        let t = edge_terms(a, b, next, q, nl);
        if t.mixed.wrapping_mul(orientation.signum()) >= 0 {
            continue;
        }
        if t.ta >= 0 && t.tb < 0 {
            let t1 = t.tb.wrapping_neg();
            let s = t.ta.wrapping_add(t1);
            let point = [0, 1, 2].map(|k| {
                crate::resource_wheel::div_with_adjustment(
                    b[k].wrapping_mul(t1).wrapping_add(a[k].wrapping_mul(t.ta)),
                    s,
                )
            });
            let c = vector_product_q12(minus(b, a), nl);
            let normal = rotate_location_to_world(normalize_q12(c), m_world);
            return Some(Contact::Edge { point, normal });
        }
        // The END vertex of the outside edge; normal = rotate(normalise(vertex − a_ref)).
        if t.tv < 0 && t.ta < 0 {
            let c = vector_product_q12(minus(next, a), nl);
            let normal = rotate_location_to_world(normalize_q12(c), m_world);
            return Some(Contact::Vertex { normal, point: b });
        }
    }
    Some(Contact::Face {
        node_normal,
        point: q,
    })
}

/// Limit of the contact list (`[0x6c98d8] < 0x10`).
pub const MAX_CONTACTS: usize = 16;

/// An entry of the list (`[0x6c9708]`, `[0x6c979c]`, `[0x6c97dc]`, `[0x6c9644]`, `[0x6c95b4]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoggedContact {
    pub object: u32,
    pub node: u32,
    pub point: [i32; 3],
    pub normal: [i32; 3],
    /// 1 = face.
    pub flag: u8,
}

/// What step (5) of `FUN_00444050` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Record {
    /// Duplicate (`[0x6c98e0] != 0`): the node was already in the contacts of the DETECTION OF THE
    /// SAME STEP. Only happens when the response repeats the detection.
    Duplicated,
    /// Type 4 (`[0x6c989c]=1`) or 7 (`[0x6c989d]=1`): not recorded; `y` goes to `[0x6c98d4]`.
    Trigger { kind: u8, y: i32 },
    /// Recorded at position `n`.
    Logged(usize),
    /// List with 16: nothing recorded.
    Full,
}

/// `FUN_00444050` steps (1) and (5). `previous` = the nodes of `[0x6c979c+4k]`, `k < [0x6c98bc]`
/// (those of the detection of the SAME step).
pub fn log_contact(
    list: &mut Vec<LoggedContact>,
    previous: &[u32],
    persistent: bool,
    material_kind: u8,
    y_trigger: i32,
    new: LoggedContact,
) -> Record {
    if persistent && previous.contains(&new.node) {
        return Record::Duplicated;
    }
    if material_kind == 4 || material_kind == 7 {
        return Record::Trigger {
            kind: material_kind,
            y: y_trigger,
        };
    }
    if list.len() >= MAX_CONTACTS {
        return Record::Full;
    }
    list.push(new);
    Record::Logged(list.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIM: Limits = [0, 100, 0, 100, 0, 100];

    #[test]
    fn swept_per_axis() {
        let l = [-10, 10, -20, 20, -30, 30];
        assert_eq!(swept_box(l, [5, 0, -7]), [-15, 10, -20, 20, -30, 37]);
        assert_eq!(swept_box(l, [1, -1, 0]), [-11, 10, -20, 21, -30, 30]);
    }

    #[test]
    fn triangle_inside_stays_equal() {
        let t = [[10, 10, 10], [50, 10, 10], [10, 50, 10]];
        assert_eq!(crop_polygon(&t, LIM), t.to_vec());
    }

    #[test]
    fn triangle_outside_empty() {
        let t = [[200, 10, 10], [250, 10, 10], [200, 50, 10]];
        assert!(crop_polygon(&t, LIM).is_empty());
    }

    #[test]
    fn cut_in_a_axis() {
        let t = [[50, 10, 10], [150, 10, 10], [50, 50, 10]];
        let r = crop_polygon(&t, LIM);
        assert_eq!(r.len(), 4);
        assert!(r.iter().all(|p| p[0] <= 100 && p[0] >= 50));
        assert!(r.contains(&[100, 10, 10]));
        assert_eq!(r[0], [50, 10, 10]);
        assert_eq!(r[1], [100, 10, 10]);
    }

    #[test]
    fn intersection_truncates_and_corrects_negative_rest() {
        let p = intersection([-1, 0, 0], [3, 0, 0], 0, 0);
        assert_eq!(p, [0, 0, 0]);
        let p = intersection([0, 0, 0], [3, 0, 0], 0, 1);
        assert_eq!(p[0], 0 - ((0 - 3) * 1364 >> 12));
    }

    #[test]
    fn side_and_descent() {
        let mut tab = [0u32; 16];
        for i in 0..8 {
            tab[i] = 1 << i;
            tab[i + 8] = 1 << (i + 8);
        }
        assert_eq!(corner_side([-4; 8], tab), 0xff);
        assert_eq!(corner_side([4; 8], tab), 0xff00);
        assert_eq!(corner_side([3, -3, 0, 0, 0, 0, 0, 0], tab), 0);
    }

    #[test]
    fn side_by_8_corner_corners_rule() {
        assert_eq!(side_by_corners([-5; 8]), (1, 5));
        assert_eq!(
            side_by_corners([-40, -40, -40, -40, -40, -40, -40, 0x10]),
            (1, -0x10)
        );
        assert_eq!(side_by_corners([-0x11, 0x11, 0, 0, 0, 0, 0, 0]), (0, 0));
        assert_eq!(
            side_by_corners([-0x10, 0x11, 0, 0, 0, 0, 0, 0]),
            (0xff, -0x10)
        );
        assert_eq!(side_by_corners([0x20; 8]), (0xff, 0x20));
    }

    #[test]
    fn depths_are_raw_distances() {
        let d = [1, -2, 3, -4, 5, -6, 7, -8];
        assert_eq!(depths_per_side(1, d), Some(d.map(i64::from)));
        assert_eq!(depths_per_side(0xff, d), Some(d.map(i64::from)));
        assert_eq!(depths_per_side(0, d), None);
    }

    #[test]
    fn rotated_corners_add_before_shift() {
        let box_ = [-100, 100, -20, 30, -400, 500];
        let id = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        let c = rotated_box_corners(box_, &id);
        assert_eq!(c[0], [-100, -20, -400]);
        assert_eq!(c[7], [100, 30, 500]);
        assert_eq!(c[5], [100, -20, 500]);
        let r = [0, 0, 4096, 0, 4096, 0, -4096, 0, 0];
        assert_eq!(rotated_box_corners(box_, &r)[1], [-400, -20, -100]);
        let m = [2048, 2048, 0, 0, 4096, 0, 0, 0, 4096];
        assert_eq!(rotated_box_corners([1, 1, 1, 1, 0, 0], &m)[0], [1, 1, 0]);
    }

    #[test]
    fn reference_vertex_and_first_near() {
        assert_eq!(reference_vertex(&[[1000, 0, 0], [1, 1, 1]]), Some([1000, 0, 0]));
        assert_eq!(
            reference_vertex(&[[2000, 0, 0], [999, 0, 0], [1, 0, 0]]),
            Some([999, 0, 0])
        );
        assert_eq!(
            reference_vertex(&[[3000, 0, 0], [1500, 0, 0], [1500, 0, 1], [1200, 0, 0]]),
            Some([1200, 0, 0])
        );
        assert_eq!(reference_vertex(&[]), None);
    }

    #[test]
    fn edge_against_perpendicular_normal_two_edge() {
        let tri = [[0, 0, 0], [0, 200, 0], [200, 0, 0]];
        let n = [0, 0, 4096];
        let id = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        let box_ = [-300, 100, -100, 300, -500, 500];
        let c = rotated_box_corners(box_, &id);
        let r = edge_against_edge(&tri, n, &c, [0; 3], &c, [0; 3]).expect("crosses");
        eprintln!("{r:?}");
        assert_eq!(r.normal, [0, 4096, 0]);
        assert_eq!(r.distance, -104);
        assert!((4090..=4096).contains(&r.n_ref), "{}", r.n_ref);
        let r2 = edge_against_edge(&tri, n, &c, [0, 50, 0], &c, [0, 50, 0]).expect("crosses");
        assert_eq!(r2.distance, -54);
        let b = edge_arm(box_, &r);
        eprintln!("arm {b:?}");
        assert_eq!(b[1..], [-100, 0]);
        let big = [[0, -2000, 0], [0, 2000, 0], [4000, 0, 0]];
        let inside = rotated_box_corners([200, 600, -100, 300, -500, 500], &id);
        let r3 = edge_against_edge(&big, n, &inside, [0; 3], &inside, [0; 3]).unwrap();
        assert!(r3.distance > 0, "{r3:?}");
        let far = rotated_box_corners([-300, 100, -100, 300, 10, 500], &id);
        assert!(edge_against_edge(&tri, n, &far, [0; 3], &far, [0; 3]).is_err());
    }

    #[test]
    fn face_depth_is_minus_maximum_or_minimum_with_4() {
        let dist = [-30, -2, -50, -9, -40, -70, -6, -100];
        let n = [0i16, 4096, -1];
        assert_eq!(face_depth(1, dist, n), Some(([0, -4096, 1], -2)));
        let far = dist.map(|d| d - 2);
        assert_eq!(face_depth(1, far, n).map(|r| r.1), Some(0));
        let outside = [30, 3, 50, 9, 40, 70, 6, 100];
        assert_eq!(face_depth(0xff, outside, n), Some(([0, 4096, -1], -1)));
        assert_eq!(face_depth(0xff, outside.map(|d| d + 1), n).map(|r| r.1), Some(0));
        assert_eq!(face_depth(0, outside, n), None);
    }

    #[test]
    fn corner_winner_and_more_side_background() {
        let d = [3, 7, 7, -2, -2, 0, 1, 5];
        assert_eq!(winner_corner(1, d), Some(1), "the largest, the first of a tie");
        assert_eq!(winner_corner(0xff, d), Some(3), "the smallest, the first of a tie");
        assert_eq!(winner_corner(0, d), None);
    }

    #[test]
    fn face_arm_and_box_corner() {
        let box_ = [-100, 100, -20, 30, -400, 500];
        let d = [0, 0, 0, 0, 0, 0, 0, -9];
        assert_eq!(contact_arm([1, 2, 3], 1, 0xff, d, box_), [100, 30, 500]);
        let d = [0, 0, 0, 0, 0, 0, -9, 0];
        assert_eq!(contact_arm([1, 2, 3], 1, 0xff, d, box_), [-100, 30, 500]);
        assert_eq!(contact_arm([1, 2, 3], 0, 0xff, d, box_), [1, 2, 3], "edge");
        assert_eq!(contact_arm([1, 2, 3], 1, 0, d, box_), [1, 2, 3], "side 0");
    }

    #[test]
    fn vector_and_rotation() {
        let x = [0x1000, 0, 0];
        let y = [0, 0x1000, 0];
        assert_eq!(vector_product_q12(x, y), [0, 0, 0x1000]);
        assert_eq!(vector_product_q12(y, x), [0, 0, -0x1000]);
        let id = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        assert_eq!(rotate_location_to_world([5, -6, 7], id), [5, -6, 7]);
        let m = [0, 0x1000, 0, 0x1000, 0, 0, 0, 0, -0x1000];
        assert_eq!(rotate_location_to_world([1, 2, 3], m), [2, 1, -3]);
        assert_eq!(
            rotate_location_to_world([-1, 0, 0], [1, 0, 0, 0, 0, 0, 0, 0, 0]),
            [-1, 0, 0]
        );
    }

    #[test]
    fn negative_small_floor_of_minus_one() {
        let s = f64::from(SCALE_2_12);
        assert_eq!(SCALE_2_12.to_bits(), 0x3980_0000);
        assert_eq!(floor(-1.0 * s), -1);
        assert_eq!(floor(0.0), 0);
        assert_eq!(floor(4095.0 * s), 0);
        assert_eq!(floor(4096.0 * s), 1);
        assert_eq!(floor(-4097.0 * s), -2);
    }

    #[test]
    fn edge_weights_carry_original_floor() {
        let t = edge_terms([100, 900, 0], [100, -100, 0], [100, -100, 0], [0; 3], NL);
        assert_eq!((t.ta, t.tb), (24, -220));
        assert!(t.mixed < 0);
        assert_eq!(crate::resource_wheel::div_with_adjustment(-100 * 220 + 900 * 24, 244), -2);
    }

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
    const NL: [i32; 3] = [0, 0, 0x1000];
    const QUAD: [[i32; 3]; 4] = [[0, 0, 0], [1000, 0, 0], [1000, 1000, 0], [0, 1000, 0]];

    #[test]
    fn point_inside_and_face() {
        let c = contact_in_polygon(&QUAD, NL, [0, 0, 0], [0, 0, 1], [0; 3], ID, 1).unwrap();
        assert_eq!(
            c,
            Contact::Face {
                node_normal: [0, 0, 1],
                point: [0, 0, 0]
            }
        );
        assert_eq!(c.flag_face(), 1);
    }

    #[test]
    fn outside_of_one_edge_edge_or_vertex() {
        let tri = [[0, 0, 0], [0, 1000, 0], [0, 0, 1000]];
        assert!(
            contact_in_polygon(&tri[..2], [0x1000, 0, 0], [0; 3], [1, 0, 0], [0; 3], ID, 1)
                .is_none()
        );
    }

    #[test]
    fn edge_is_vertex_with_q_outside_triangle() {
        let tri = [[100, -100, 0], [1100, -100, 0], [100, 900, 0]];
        let r = contact_in_polygon(&tri, NL, [0; 3], [0, 0, 1], [0; 3], ID, 1).unwrap();
        match r {
            Contact::Edge { point, normal } => {
                assert_eq!(point, [100, -2, 0]);
                let cross = vector_product_q12([0, -1000, 0], NL);
                assert_eq!(cross, [-1000, 0, 0]);
                assert_eq!(normal, rotate_location_to_world(normalize_q12(cross), ID));
            }
            other => panic!("expected an edge, got {other:?}"),
        }
        assert_eq!(r.flag_face(), 0);
    }

    #[test]
    fn edge_order_begins_in_n_minus_1_to_0() {
        let r = [
            [-500, 100, 0],
            [500, 100, 0],
            [500, -100, 0],
            [-500, -100, 0],
        ];
        let c = contact_in_polygon(&r, NL, [0; 3], [0, 0, 1], [0; 3], ID, 1).unwrap();
        match c {
            // ta = floor(20 000/4096) = 4, −tb = 5: y = (100·5 − 100·4)/9 = 11.
            Contact::Edge { point, .. } => assert_eq!(point, [-500, 11, 0]),
            other => panic!("expected an edge, got {other:?}"),
        }
    }

    #[test]
    fn vertex_when_pe_falls_outside_two_edges() {
        let tri = [[100, 100, 0], [1100, 100, 0], [100, 1100, 0]];
        let nl = NL;
        let a = contact_in_polygon(&tri, nl, [0; 3], [0, 0, 1], [0, 0, 0], ID, 1).unwrap();
        let b = contact_in_polygon(&tri, nl, [0; 3], [0, 0, 1], [0, 0, 0], ID, -1).unwrap();
        let v = [a, b]
            .into_iter()
            .find(|c| matches!(c, Contact::Vertex { .. }));
        match v {
            Some(Contact::Vertex { point, normal }) => {
                assert_eq!(point, [100, 100, 0]);
                let c = vector_product_q12([1000, -1000, 0], nl);
                assert_eq!(normal, rotate_location_to_world(normalize_q12(c), ID));
            }
            other => panic!("expected a vertex, got {other:?} / {a:?} / {b:?}"),
        }
        assert_eq!(
            Contact::Vertex {
                normal: [0; 3],
                point: [0; 3]
            }
            .flag_face(),
            0
        );
    }

    fn c(node: u32) -> LoggedContact {
        LoggedContact {
            object: 1,
            node,
            point: [0; 3],
            normal: [0; 3],
            flag: 1,
        }
    }

    #[test]
    fn record_limit_16_triggers_is_dedup() {
        let mut l = Vec::new();
        for i in 0..16 {
            assert_eq!(
                log_contact(&mut l, &[], false, 1, 0, c(i)),
                Record::Logged(i as usize)
            );
        }
        assert_eq!(
            log_contact(&mut l, &[], false, 1, 0, c(99)),
            Record::Full
        );
        assert_eq!(l.len(), 16);
        assert_eq!(
            log_contact(&mut l, &[], false, 4, 77, c(100)),
            Record::Trigger { kind: 4, y: 77 }
        );
        assert_eq!(
            log_contact(&mut l, &[], false, 7, -5, c(101)),
            Record::Trigger { kind: 7, y: -5 }
        );
        assert_eq!(l.len(), 16);
        let mut l = Vec::new();
        assert_eq!(
            log_contact(&mut l, &[5, 6], true, 1, 0, c(6)),
            Record::Duplicated
        );
        assert_eq!(
            log_contact(&mut l, &[5, 6], true, 4, 9, c(6)),
            Record::Duplicated
        );
        assert_eq!(
            log_contact(&mut l, &[5, 6], false, 1, 0, c(6)),
            Record::Logged(0)
        );
        assert_eq!(
            log_contact(&mut l, &[5, 6], true, 1, 0, c(7)),
            Record::Logged(1)
        );
        assert_eq!(l[0].node, 6);
    }
}
