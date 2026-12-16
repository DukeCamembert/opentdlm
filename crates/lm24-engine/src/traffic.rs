//! AI traffic: what `AiSenseTrack` (`0x42e590`) does with the other cars. Boxes (`FUN_00437d30`),
//! overlaps (`FUN_004374a0`, `FUN_00437890`), the path around the car ahead (`FUN_00438ac0` →
//! `FUN_004386f0` → `FUN_00438430`), the mask of occupied lines (`CarTrackSurfaceFlags` `0x4794c0`,
//! `+0x548`) and the lateral offsets of the node lines (`FUN_004243f0`, `node+0x54..0x5a`).
//!
//! Everything is in `u` (`pos >> 6`), as in the original; the rewrite's nodes keep `raw` and are
//! converted here ([`center_u`], [`edge`], [`rel_line`]).

use crate::ai::{No, NODE_LINES};
use lm24_data::car_contacts::normalize_q12;

/// `DAT_004a7900[i] = 1 << i`.
#[inline]
pub fn bit(i: i32) -> u32 {
    if (0..32).contains(&i) {
        1u32 << i
    } else {
        0
    }
}

/// `FUN_004532b0(a, b)`: binary search of `min(|a|, |b|)` in the sine table `DAT_004b619a`
/// (`COS.BIN`, [`lm24_data::cos::sin_exact_q12`]), then the quadrants. Only gives the angle for a
/// normalised vector.
pub fn angle_4532b0(a: i32, b: i32) -> i32 {
    let mut m = a.wrapping_abs();
    let ib = b.wrapping_abs();
    let swap = ib < m;
    if swap {
        m = ib;
    }
    let mut i = 0usize;
    let mut this_step = 0x200usize;
    while this_step != 0 {
        if i32::from(lm24_data::cos::sin_exact_q12(i + this_step)) <= m {
            i += this_step;
        }
        this_step >>= 1;
    }
    let mut r = i as i32;
    if swap {
        r = 0x400 - r;
    }
    if a < 0 || b < 0 {
        if a < 0 && b >= 0 {
            r += 0xc00;
        } else if a < 0 && b < 0 {
            r = 0x400 - r;
        } else {
            r += 0x400;
        }
    } else {
        r = 0xc00 - r;
    }
    r
}

/// `FUN_00448a30`: dot product with a `>> 12` per term.
#[inline]
fn internal(a: [i32; 3], b: [i32; 3]) -> i32 {
    (a[0].wrapping_mul(b[0]) >> 12)
        .wrapping_add(a[1].wrapping_mul(b[1]) >> 12)
        .wrapping_add(a[2].wrapping_mul(b[2]) >> 12)
}

/// The game's division, `x / d + (x % d >> 31)`.
#[inline]
fn div(x: i32, d: i32) -> i32 {
    if d == 0 {
        return 0;
    }
    x.wrapping_div(d).wrapping_add(x.wrapping_rem(d) >> 31)
}

/// O `|x|` do original (`(x ^ s) − s`).
#[inline]
fn abs(x: i32) -> i32 {
    x.wrapping_abs()
}

/// Node centre in `u` (`+0x00/04/08`).
#[inline]
pub fn center_u(node: &No) -> [i32; 3] {
    node.center.map(|v| v >> 6)
}

/// A node point (stored in `raw`) as the centre-relative `i16` the original keeps.
#[inline]
fn rel(node: &No, p: [i32; 3]) -> [i32; 3] {
    let c = center_u(node);
    [0, 1, 2].map(|k| ((p[k] >> 6) - c[k]) as i16 as i32)
}

/// Edge `+0x0c + 6·p` (`side = 0`) or `+0x18 + 6·p` (`side = 1`), relative to the centre, with the
/// line parity `p` (`DAT_006c7d04 = +0x26b4 & 1`): `p = 0` is points 0/1, `p = 1` points 2/3.
#[inline]
pub fn edge(node: &No, p: usize, side: usize) -> [i32; 3] {
    let b = if p == 0 { node.edges[side] } else { node.odd_edges[side] };
    rel(node, b)
}

/// Point of line `l` (`+0x24 + 6·l`), relative to the centre.
#[inline]
pub fn rel_line(node: &No, l: usize) -> [i32; 3] {
    rel(node, node.lines[l.min(NODE_LINES - 1)])
}

/// Middle of the odd edges (`(+0x12 >> 1) + (+0x1e >> 1)`), relative to the centre.
#[inline]
fn odd_middle(node: &No) -> [i32; 3] {
    let a = rel(node, node.odd_edges[0]);
    let b = rel(node, node.odd_edges[1]);
    [0, 1, 2].map(|k| (a[k] >> 1) + (b[k] >> 1))
}

/// The normal (`(−d.z, 0, d.x)`) of the normalised edge `from → to` (`FUN_0042a660`).
#[inline]
fn normal(from: [i32; 3], to: [i32; 3]) -> [i32; 3] {
    let d = normalize_q12([to[0].wrapping_sub(from[0]), 0, to[2].wrapping_sub(from[2])]);
    [-d[2], 0, d[0]]
}

/// `FUN_004243f0` (at load): lateral offsets `node+0x54/56/58/5a` of lines 0/1/2/3. Lines 0 and 2
/// are measured from the centre, 1 and 3 from the middle of the odd edges.
pub fn lateral_4243f0(nodes: &mut [No]) {
    let n = nodes.len();
    if n == 0 {
        return;
    }
    let mut out = vec![[0i16; 4]; n];
    for c in 0..n {
        let p = if c == 0 { n - 1 } else { c - 1 };
        let (nc, np) = (&nodes[c], &nodes[p]);
        let nrm = normal(center_u(np), center_u(nc));
        let neg = |v: [i32; 3]| v.map(|x| -x);
        out[c][0] = internal(neg(rel_line(nc, 0)), nrm) as i16;
        out[c][2] = internal(neg(rel_line(nc, 2)), nrm) as i16;
        let mc = odd_middle(nc);
        let mp = odd_middle(np);
        let (cc, cp) = (center_u(nc), center_u(np));
        let nrm2 = normal(
            [mp[0] + cp[0], 0, mp[2] + cp[2]],
            [mc[0] + cc[0], 0, mc[2] + cc[2]],
        );
        let minus = |a: [i32; 3], b: [i32; 3]| [0, 1, 2].map(|k| a[k] - b[k]);
        out[c][1] = internal(minus(mc, rel_line(nc, 1)), nrm2) as i16;
        out[c][3] = internal(minus(mc, rel_line(nc, 3)), nrm2) as i16;
    }
    for (node, l) in nodes.iter_mut().zip(out) {
        node.lateral = l;
    }
}

/// `CarTrackSurfaceFlags` (`0x4794c0`) → `+0x548`: the bit of each line less than 500 `u` from the
/// car sideways (0 unless `|dx| + |dz| < 0x8000` from the node).
pub fn occupied_lines_548(nodes: &[No], node_540: i32, pos: [i32; 3], in_ai_line: Option<i32>) -> u32 {
    if nodes.is_empty() {
        return 0;
    }
    let n = nodes.len() as i32;
    let i = node_540.rem_euclid(n) as usize;
    let p = if i == 0 { (n - 1) as usize } else { i - 1 };
    let (nd, np) = (&nodes[i], &nodes[p]);
    let c = pos.map(|v| v >> 6);
    let cu = center_u(nd);
    if abs(cu[0].wrapping_sub(c[0])).wrapping_add(abs(cu[2].wrapping_sub(c[2]))) >= 0x8000 {
        return 0;
    }
    let minus = |a: [i32; 3], b: [i32; 3]| [0, 1, 2].map(|k| a[k].wrapping_sub(b[k]));
    let lat = internal(minus(cu, c), normal(center_u(np), cu));
    let mut bits = 0u32;
    if abs(lat.wrapping_sub(i32::from(nd.lateral[0]))) < 500 {
        bits |= 1;
    }
    if abs(lat.wrapping_sub(i32::from(nd.lateral[2]))) < 500 {
        bits |= 4;
    }
    let mi = odd_middle(nd);
    let mp = odd_middle(np);
    let cp = center_u(np);
    let a = [mi[0] + cu[0], mi[1] + cu[1], mi[2] + cu[2]];
    let b = [mp[0] + cp[0], 0, mp[2] + cp[2]];
    let lat2 = internal(minus(a, c), normal(b, a));
    if abs(lat2.wrapping_sub(i32::from(nd.lateral[1]))) < 500 {
        bits |= 2;
    }
    if abs(lat2.wrapping_sub(i32::from(nd.lateral[3]))) < 500 {
        bits |= 8;
    }
    if let Some(l) = in_ai_line {
        bits |= bit(l);
    }
    bits
}

/// A car as the traffic code reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CarInTraffic {
    /// `+0x18..+0x20` (`raw`).
    pub pos: [i32; 3],
    /// `+0x30..+0x38`.
    pub vel: [i32; 3],
    /// `+0xa4..+0xb4`.
    pub orient: [i16; 9],
    /// `+0x668..+0x670` (`u`): car centre.
    pub p668: [i32; 3],
    /// `+0x674..+0x67c`: `+0x668` of the previous step (`RaceSimulateCars` `0x47ab5a`).
    pub p674: [i32; 3],
    /// Box of mesh `*(car+0x554)+8 + 0xc8..0xd2`: min/max of `x`, `y`, `z` (recentred).
    pub box_: [i16; 6],
    /// `+0x262c`: speed.
    pub v262c: i32,
    /// `+0x548` (from the previous step: `CarTrackSurfaceFlags` runs after the drivers).
    pub lines_548: u32,
    /// `+0x512`: far away (no physics).
    pub far_512: bool,
    /// `*(car+0x554)+0xd8 & 0x10000`: in region 16 (the pit lane).
    pub region_16: bool,
    /// `+0x1eb8`: step of the pit stop script.
    pub step_1eb8: i32,
    /// `+0x5b4`: car number.
    pub number_5b4: i32,
    /// `+0x540`: node.
    pub node_540: i32,
    /// Whether it is the player's car (`DAT_004bd988`).
    pub player: bool,
}

impl CarInTraffic {
    /// `DAT_006c79f4`: mesh width.
    #[inline]
    pub fn width(&self) -> i32 {
        i32::from(self.box_[1].wrapping_sub(self.box_[0]))
    }
    /// `DAT_006c7cfc`: mesh length.
    #[inline]
    pub fn length(&self) -> i32 {
        i32::from(self.box_[5].wrapping_sub(self.box_[4]))
    }
}

/// Traffic snapshot for one car: all the cars, the order on track (`FUN_00474b90`) and which one it
/// is.
#[derive(Debug, Clone, Copy)]
pub struct Traffic<'a> {
    /// The cars, by table index (`DAT_004bd410`).
    pub cars: &'a [CarInTraffic],
    /// `DAT_004bc658`: table indices in track order.
    pub list_4bc658: &'a [usize],
    /// `DAT_004bc718`: gap from each list position to the next.
    pub interval_4bc718: &'a [i32],
    /// This car's table index.
    pub own: usize,
    /// `+0x544`: this car's position in the list.
    pub index_544: usize,
}

/// Transpose of matrix `+0xa4` (`local_84` of `FUN_00437*`): `[s0,s3,s6, s1,s4,s7, s2,s5,s8]`.
#[inline]
fn transpose(o: &[i16; 9]) -> [i32; 9] {
    let s = |k: usize| i32::from(o[k]);
    [s(0), s(3), s(6), s(1), s(4), s(7), s(2), s(5), s(8)]
}

/// The 8 box corners of `c` in the frame of `own`, with translation `d` (`u`): `T·C` truncated to
/// `i16`; each corner is `(R·corner >> 12) + (T·d >> 12)` per row.
fn corners_in_basis(own: &CarInTraffic, c: &CarInTraffic, d: [i32; 3]) -> [[i32; 3]; 8] {
    let t = transpose(&own.orient);
    let co = |k: usize| i32::from(c.orient[k]);
    let mut r = [0i32; 9];
    for row in 0..3 {
        let (a, b, cc) = (t[row * 3], t[row * 3 + 1], t[row * 3 + 2]);
        for k in 0..3 {
            r[row * 3 + k] = ((co(k) * a + co(3 + k) * b + co(6 + k) * cc) >> 12) as i16 as i32;
        }
    }
    let b = c.box_.map(i32::from);
    let corners = [
        [b[0], b[2], b[4]],
        [b[1], b[2], b[4]],
        [b[1], b[2], b[5]],
        [b[0], b[2], b[5]],
        [b[0], b[3], b[4]],
        [b[1], b[3], b[4]],
        [b[1], b[3], b[5]],
        [b[0], b[3], b[5]],
    ];
    let tr = |row: usize| {
        (t[row * 3].wrapping_mul(d[0]))
            .wrapping_add(t[row * 3 + 1].wrapping_mul(d[1]))
            .wrapping_add(t[row * 3 + 2].wrapping_mul(d[2]))
            >> 12
    };
    let tt = [tr(0), tr(1), tr(2)];
    corners.map(|p| {
        [0, 1, 2].map(|row| {
            ((r[row * 3] * p[0] + r[row * 3 + 1] * p[1] + r[row * 3 + 2] * p[2]) >> 12)
                .wrapping_add(tt[row])
        })
    })
}

/// `(C − own) >> 6` of the position.
#[inline]
fn difference(own: &CarInTraffic, c: &CarInTraffic) -> [i32; 3] {
    [0, 1, 2].map(|k| c.pos[k].wrapping_sub(own.pos[k]) >> 6)
}

/// `FUN_004374a0`: whether the box of `c` already overlaps that of `own` in `x`.
pub fn overlap_already(own: &CarInTraffic, c: &CarInTraffic) -> bool {
    let k = corners_in_basis(own, c, difference(own, c));
    let (mut a0, mut a4) = (0u32, 0u32);
    for (i, p) in k.iter().enumerate() {
        if p[0] < i32::from(own.box_[0]) {
            a0 |= 1 << i;
        } else if i32::from(own.box_[1]) < p[0] {
            a4 |= 1 << i;
        }
    }
    !(a0 == 0xff || a4 == 0xff)
}

/// `FUN_00437890`: the overlap in `x` and `z` after `k` steps (positions moved by the velocities
/// `+0x30`).
pub fn overlap_in(own: &CarInTraffic, c: &CarInTraffic, k: i32) -> bool {
    let d = [0, 1, 2].map(|i| {
        c.vel[i]
            .wrapping_mul(k)
            .wrapping_add(c.pos[i])
            .wrapping_sub(own.pos[i])
            .wrapping_sub(own.vel[i].wrapping_mul(k))
            >> 6
    });
    let q = corners_in_basis(own, c, d);
    let b = own.box_.map(i32::from);
    let (mut a0, mut a4, mut a8, mut ac) = (0u32, 0u32, 0u32, 0u32);
    for (i, p) in q.iter().enumerate() {
        if p[0] < b[0] {
            a0 |= 1 << i;
        } else if b[1] < p[0] {
            a4 |= 1 << i;
        }
        if p[2] < b[4] {
            a8 |= 1 << i;
        } else if b[5] < p[2] {
            ac |= 1 << i;
        }
    }
    !(a0 == 0xff || a4 == 0xff || a8 == 0xff || ac == 0xff)
}

/// Boxes of the cars to avoid (`DAT_006c79f8..`, 16 B: min/max `x` and `z` in the car's frame) and
/// `DAT_006c7d00` (node of the last one added).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Boxes {
    pub v: Vec<[i32; 4]>,
    pub node_7d00: i32,
}

/// `FUN_00437d30`: adds the box of `c` (in the frame of `own`) and merges those closer than
/// `DAT_006c7cfc` (the length of `own`) to each other.
pub fn join_box(boxes: &mut Boxes, own: &CarInTraffic, c: &CarInTraffic) {
    let k = corners_in_basis(own, c, difference(own, c));
    let mut new = [k[0][0], k[0][0], k[0][2], k[0][2]];
    for p in &k[1..] {
        new[0] = new[0].min(p[0]);
        new[1] = new[1].max(p[0]);
        new[2] = new[2].min(p[2]);
        new[3] = new[3].max(p[2]);
    }
    boxes.v.push(new);
    let l = own.length();
    let far = |a: i32| l <= abs(a);
    let mut b = 0usize;
    loop {
        let mut joined = false;
        let mut a: isize = 0;
        while (a as usize) < boxes.v.len() {
            let ai = a as usize;
            if ai != b {
                let ca = boxes.v[b];
                let cb = boxes.v[ai];
                let x_far = far(ca[0].wrapping_sub(cb[1]))
                    && far(cb[0].wrapping_sub(ca[1]))
                    && far(cb[0].wrapping_sub(ca[0]))
                    && far(cb[1].wrapping_sub(ca[1]));
                let z_far = far(ca[2].wrapping_sub(cb[3]))
                    && far(cb[2].wrapping_sub(ca[3]))
                    && far(cb[2].wrapping_sub(ca[2]))
                    && far(cb[3].wrapping_sub(ca[3]));
                if !(x_far || z_far) {
                    let mut m = ca;
                    if cb[0] < ca[0] {
                        m[0] = cb[0];
                    }
                    if m[1] < cb[1] {
                        m[1] = cb[1];
                    }
                    if cb[2] < m[2] {
                        m[2] = cb[2];
                    }
                    if m[3] < cb[3] {
                        m[3] = cb[3];
                    }
                    boxes.v[b] = m;
                    boxes.v.remove(ai);
                    a -= 1;
                    joined = true;
                }
            }
            a += 1;
        }
        if joined {
            b = 0;
        } else {
            b += 1;
        }
        if boxes.v.len() <= b {
            break;
        }
    }
    boxes.node_7d00 = c.node_540;
}

/// `FUN_00438430`: segment `pa → pb` (car frame) against box `cx`. When outside on one side, adds
/// the bit (`2` `x` above, `4` below, `8` `z` above, `0x10` below) to `flags`.
fn segment_against_box(pa: [i32; 2], pb: [i32; 2], cx: [i32; 4], flags: &mut u32) -> bool {
    let (xa, za, xb, zb) = (pa[0], pa[1], pb[0], pb[1]);
    let [xmin, xmax, zmin, zmax] = cx;
    if xmax < xa && xmax < xb {
        *flags |= 2;
        return false;
    }
    if xa < xmin && xb < xmin {
        *flags |= 4;
        return false;
    }
    if zmax < za && zmax < zb {
        *flags |= 8;
        return false;
    }
    if za < zmin && zb < zmin {
        *flags |= 0x10;
        return false;
    }
    let cross = |a: i32, b: i32, v: i32| (a < v && v < b) || (v < a && b < v);
    if cross(xa, xb, xmax) {
        let t = div(xmax.wrapping_sub(xb).wrapping_mul(0x1000), xa.wrapping_sub(xb));
        let z = zb.wrapping_add(za.wrapping_sub(zb).wrapping_mul(t) >> 12);
        if zmin <= z && z <= zmax {
            return true;
        }
    }
    if cross(xa, xb, xmin) {
        let t = div(xmin.wrapping_sub(xb).wrapping_mul(0x1000), xa.wrapping_sub(xb));
        let z = zb.wrapping_add(za.wrapping_sub(zb).wrapping_mul(t) >> 12);
        if zmin <= z && z <= zmax {
            return true;
        }
    }
    if cross(za, zb, zmax) {
        let t = div(zmax.wrapping_sub(zb).wrapping_mul(0x1000), za.wrapping_sub(zb));
        let x = xb.wrapping_add(xa.wrapping_sub(xb).wrapping_mul(t) >> 12);
        if xmin <= x && x <= xmax {
            return true;
        }
    }
    if cross(za, zb, zmin) {
        let t = div(zmin.wrapping_sub(zb).wrapping_mul(0x1000), za.wrapping_sub(zb));
        let x = xb.wrapping_add(xa.wrapping_sub(xb).wrapping_mul(t) >> 12);
        if xmin <= x && x <= xmax {
            return true;
        }
    }
    false
}

/// The planner (`FUN_00438ac0`) and its globals.
#[derive(Debug, Clone)]
pub struct Planner<'a> {
    pub own: &'a CarInTraffic,
    pub boxes: &'a [[i32; 4]],
    pub nodes: &'a [No],
    /// `DAT_006c7d04`: line parity (`+0x26b4 & 1`).
    pub p: usize,
    /// `DAT_006c9514`: nodes up to the last car added.
    pub target_9514: i32,
    /// `DAT_006c7d08`: cost of the best path.
    pub best_cost: i32,
    /// `DAT_006c7d0c`: points of the best path.
    pub best_n: i32,
    /// `DAT_006c7d10`: points of the current path.
    pub n: i32,
    /// `DAT_006c9518`: the calls.
    pub calls: i32,
    /// `DAT_006c8914..`: the current path.
    pub points: Vec<[i32; 3]>,
    /// `DAT_006c7d14..`: the best path.
    pub best: Vec<[i32; 3]>,
}

impl<'a> Planner<'a> {
    fn write(&mut self, i: i32, p: [i32; 3]) {
        let i = i.max(0) as usize;
        if self.points.len() <= i {
            self.points.resize(i + 1, [0; 3]);
        }
        self.points[i] = p;
    }

    fn best_guard(&mut self) {
        if self.n >= 0 {
            let k = (self.n as usize + 1).min(self.points.len());
            self.best = self.points[..k].to_vec();
        }
    }

    fn ahead(&self, k: i32) -> i32 {
        let n = self.nodes.len() as i32;
        let e = self.own.node_540;
        if k < e {
            n + k - e
        } else {
            k - e
        }
    }

    /// `FUN_004386f0`: whether the segment `from → to`, with the car's width, is clear of all boxes
    /// and, with `j < 4`, stays between the edges of the previous `3 − j` nodes.
    fn free(&self, from: [i32; 3], to: [i32; 3], j: i32, node: i32) -> bool {
        let o = &self.own.orient;
        let s = |k: usize| i32::from(o[k]);
        let (px, pz) = (self.own.pos[0] >> 6, self.own.pos[2] >> 6);
        let r0 = [from[0].wrapping_sub(px), from[2].wrapping_sub(pz)];
        let r1 = [to[0].wrapping_sub(px), to[2].wrapping_sub(pz)];
        let i4 = r0[0].wrapping_mul(s(0)).wrapping_add(r0[1].wrapping_mul(s(6))) >> 12;
        let l4c = r0[1].wrapping_mul(s(8)).wrapping_add(r0[0].wrapping_mul(s(2))) >> 12;
        let i7 = (s(6).wrapping_mul(r1[1]) >> 12).wrapping_add(s(0).wrapping_mul(r1[0]) >> 12);
        let i3 = (r1[0].wrapping_mul(s(2)) >> 12).wrapping_add(r1[1].wrapping_mul(s(8)) >> 12);
        let d = normalize_q12([i7.wrapping_sub(i4), 0, i3.wrapping_sub(l4c)]);
        let w2 = self.own.width() >> 1;
        let l1c = (d[2].wrapping_mul(-0x1000) >> 12).wrapping_mul(w2) >> 12;
        let l14 = w2.wrapping_mul(d[0].wrapping_shl(12) >> 12) >> 12;
        let pts = [
            [i4 - l1c, l4c - l14],
            [i4 + l1c, l4c + l14],
            [i7 - l1c, i3 - l14],
            [i7 + l1c, i3 + l14],
        ];
        for cx in self.boxes {
            let mut f = 0u32;
            for (a, b) in [(0, 1), (1, 3), (2, 3), (0, 2)] {
                if segment_against_box(pts[a], pts[b], *cx, &mut f) {
                    return false;
                }
            }
            if f == 0x1e {
                return false;
            }
        }
        if j < 4 {
            let n = self.nodes.len() as i32;
            let mut k = 3 - j;
            let mut node = node - 1;
            if node < 0 {
                node += n;
            }
            let dir = normalize_q12([to[0].wrapping_sub(from[0]), 0, to[2].wrapping_sub(from[2])]);
            let a0 = angle_4532b0(dir[0], dir[2]);
            let lap = |a: i32| {
                let mut d = a - a0;
                if a < a0 {
                    d += 0x1000;
                } else if 0xfff < d {
                    d -= 0x1000;
                }
                d
            };
            while k != 0 {
                let nd = &self.nodes[node.rem_euclid(n) as usize];
                let c = center_u(nd);
                let e0 = edge(nd, self.p, 0);
                let a1 = angle_4532b0(e0[0] + c[0] - from[0], e0[2] + c[2] - from[2]);
                if 0x7ff < lap(a1) {
                    return false;
                }
                let e1 = edge(nd, self.p, 1);
                let v = normalize_q12([e1[0] + c[0] - from[0], 0, e1[2] + c[2] - from[2]]);
                if lap(angle_4532b0(v[0], v[2])) < 0x801 {
                    return false;
                }
                node = if node < 1 { node - 1 + n } else { node - 1 };
                k -= 1;
            }
        }
        true
    }

    /// An edge point (`side` 0/1) of node `k`, pulled inwards by the width (`DAT_006c79f4`).
    fn edge_point(&self, k: i32, side: usize) -> [i32; 3] {
        let nd = &self.nodes[k.rem_euclid(self.nodes.len() as i32) as usize];
        let e = edge(nd, self.p, side);
        let c = center_u(nd);
        let mut p = [c[0] + e[0], c[1] + e[1], c[2] + e[2]];
        let v = normalize_q12([-e[0], 0, -e[2]]);
        let w = self.own.width();
        p[0] = p[0].wrapping_add(v[0].wrapping_mul(w) >> 12);
        p[2] = p[2].wrapping_add(w.wrapping_mul(v[2]) >> 12);
        p
    }

    /// `FUN_00438ac0` (recursive): from `from` (at node `node`), tries the centres (parity 0 only),
    /// the 0 edges and the 1 edges of nodes `node + 5` backwards, keeping the cheapest path.
    pub fn trace(&mut self, from: [i32; 3], node: i32, cost: i32, side: i32) {
        let nn = self.nodes.len() as i32;
        if 0x32 < self.calls {
            self.n -= 1;
            return;
        }
        self.calls += 1;
        if self.best_cost < cost {
            self.n -= 1;
            return;
        }
        let mut l40;
        let mut l48;
        // The centres (`DAT_006c7d04 == 0`).
        'a: {
            if self.p == 0 {
                let mut k = node + 5;
                if nn <= k {
                    k -= nn;
                }
                let mut j = 0;
                loop {
                    let pnt = center_u(&self.nodes[k.rem_euclid(nn) as usize]);
                    let ok = self.free(from, pnt, j, k);
                    l48 = self.n;
                    if ok {
                        l40 = if side != 0 { cost + j } else { cost + 1 };
                        if self.best_cost < l40 {
                            l40 = self.best_cost;
                            break 'a;
                        }
                        self.write(self.n, pnt);
                        let u = self.n + 1;
                        if self.ahead(k) < self.target_9514 {
                            self.n = u;
                            self.trace(pnt, k, l40, 0);
                        } else {
                            if self.best_cost <= l40 {
                                l40 = self.best_cost;
                                break 'a;
                            }
                            self.best_guard();
                            self.n = u;
                            self.best_n = self.n;
                            break 'a;
                        }
                    }
                    if j == 4 {
                        l40 = self.best_cost;
                        l48 = self.n;
                        break 'a;
                    }
                    j += 1;
                    k -= 1;
                    if k < 0 {
                        k += nn;
                    }
                }
            } else {
                l40 = self.best_cost;
                l48 = self.n;
            }
        }
        // The 0 edges.
        let mut l38 = node + 5;
        let mut k = l38;
        if nn <= l38 {
            k = l38 - nn;
        }
        let mut j = 0;
        let mut l4c;
        loop {
            let p = self.edge_point(k, 0);
            self.n = l48;
            self.best_cost = l40;
            let ok = self.free(from, p, j, k);
            l48 = self.n;
            if ok {
                l4c = if side != -1 { cost + j } else { cost + 1 };
                if self.best_cost < l4c {
                    l4c = self.best_cost;
                    break;
                }
                self.write(self.n, p);
                let u = self.n + 1;
                if self.ahead(k) < self.target_9514 {
                    self.n = u;
                    self.trace(p, k, l4c, -1);
                    l48 = self.n;
                } else {
                    if self.best_cost <= l4c {
                        l4c = self.best_cost;
                        break;
                    }
                    self.best_guard();
                    self.n = u;
                    self.best_n = u;
                    break;
                }
            }
            if j == 5 {
                l4c = self.best_cost;
                break;
            }
            j += 1;
            k = if k < 1 { k - 1 + nn } else { k - 1 };
            l40 = self.best_cost;
        }
        // The 1 edges.
        if nn <= l38 {
            l38 -= nn;
        }
        let mut j = 0;
        loop {
            let p = self.edge_point(l38, 1);
            self.n = l48;
            self.best_cost = l4c;
            let ok = self.free(from, p, j, l38);
            l48 = self.n;
            if ok {
                let c2 = if side != 1 { cost + j } else { cost + 1 };
                if self.best_cost < c2 {
                    break;
                }
                self.write(self.n, p);
                let u = self.n + 1;
                if self.target_9514 <= self.ahead(l38) {
                    if c2 < self.best_cost {
                        self.best_guard();
                        self.n = u;
                        self.best_n = u;
                        self.best_cost = c2;
                    }
                    break;
                }
                self.n = u;
                self.trace(p, l38, c2, 1);
                l48 = self.n;
            }
            if j == 5 {
                break;
            }
            j += 1;
            l38 -= 1;
            if l38 < 0 {
                l38 += nn;
            }
            l4c = self.best_cost;
        }
        self.n = l48 - 1;
    }
}

/// Crossing of the two trajectories (`0x42f091..0x42f1af`): `P1 = 668(own)`, `P2 = P1 + vel >> 6`,
/// `Q1 = 668(C)`, `Q2 = Q1 + vel(C) >> 6`, in `float` like the original (each `FST float` rounds to
/// `f32`).
pub fn crossing(p1: [i32; 3], p2: [i32; 3], q1: [i32; 3], q2: [i32; 3]) -> Option<f32> {
    let f = |v: i32| v as f32;
    let i1 = p2[0].wrapping_sub(p1[0]);
    let f50 = f(i1);
    let i2 = q2[2].wrapping_sub(q1[2]);
    let f4c = f(i2);
    let r1 = f64::from(i2) * f64::from(f50);
    let i3 = p2[2].wrapping_sub(p1[2]);
    let f48 = f(i3);
    let i4 = q2[0].wrapping_sub(q1[0]);
    let f44 = f(i4);
    let r2 = f64::from(i4) * f64::from(f48);
    let den = (r1 - r2) as f32;
    if den.to_bits() & 0x7fff_ffff == 0 {
        return None;
    }
    let i5 = p1[2].wrapping_sub(q1[2]);
    let f3c = f(i5);
    let s1 = f64::from(i5) * f64::from(f44);
    let i6 = p1[0].wrapping_sub(q1[0]);
    let f44b = f(i6);
    let s2 = f64::from(i6) * f64::from(f4c);
    let ua = ((s1 - s2) / f64::from(den)) as f32;
    let ub = ((f64::from(f50) * f64::from(f3c) - f64::from(f48) * f64::from(f44b)) / f64::from(den))
        as f32;
    if !(ua >= 0.0) || !(ub >= 0.0) {
        return None;
    }
    Some(ua)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car(pos_u: [i32; 3]) -> CarInTraffic {
        CarInTraffic {
            pos: pos_u.map(|v| v << 6),
            orient: [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000],
            p668: pos_u,
            p674: pos_u,
            box_: [-100, 100, 0, 80, -200, 200],
            ..Default::default()
        }
    }

    #[test]
    fn angle_and_from_heading_in_4_quadrants() {
        // `+z` = 0xc00, `+x` = 0x800, `−z` = 0x400, `−x` = 0x1000 (o `0xc00 − atan2`).
        assert_eq!(angle_4532b0(0, 0x1000), 0xc00);
        assert_eq!(angle_4532b0(0x1000, 0), 0x800);
        assert_eq!(angle_4532b0(0, -0x1000), 0x400);
        assert_eq!(angle_4532b0(-0x1000, 0), 0x1000);
        let a = angle_4532b0(2896, 2896);
        assert!((a - 0xa00).abs() <= 1, "{a:#x}");
    }

    #[test]
    fn one_same_car_front_overlaps_if_and_one_to_side_no() {
        let own = car([0, 0, 0]);
        assert!(overlap_already(&own, &car([0, 0, 1000])));
        assert!(!overlap_already(&own, &car([500, 0, 1000])));
    }

    #[test]
    fn more_fast_behind_catches_of_front_in_k_steps() {
        let mut own = car([0, 0, 0]);
        own.vel = [0, 0, 64 * 50];
        let c = car([0, 0, 1000]);
        assert!(!overlap_in(&own, &c, 5));
        assert!(overlap_in(&own, &c, 13));
    }

    #[test]
    fn two_boxes_juntas_merge_if_and_far_no() {
        let own = car([0, 0, 0]);
        let mut cx = Boxes::default();
        join_box(&mut cx, &own, &car([0, 0, 1000]));
        join_box(&mut cx, &own, &car([0, 0, 1300]));
        assert_eq!(cx.v.len(), 1, "{:?}", cx.v);
        assert_eq!(cx.v[0], [-100, 100, 800, 1500]);
        join_box(&mut cx, &own, &car([3000, 0, 9000]));
        assert_eq!(cx.v.len(), 2);
    }

    #[test]
    fn two_trajectory_crossing() {
        let ua = crossing([0, 0, 0], [10, 0, 0], [100, 0, 50], [100, 0, 40]).unwrap();
        assert!((ua - 10.0).abs() < 1e-4, "{ua}");
        assert_eq!(crossing([0, 0, 0], [10, 0, 0], [0, 0, 50], [10, 0, 50]), None);
    }
}
