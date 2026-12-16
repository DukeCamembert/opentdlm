//! Collisions between cars: `CarCollisions` (`0x481d70`) and the pair solver `FUN_0047ddd0`
//! (`0x47ddd0`).
//!
//! For each pair of cars close to each other:
//! 1. the 8 corners of one's box go to the frame of the other; if all are outside one face, that
//!   face separates them and is cached;
//! 2. if no corner is inside, the edges are tested against the faces;
//! 3. with contact, the response uses the most recent separating plane: separation, impulse,
//!   rotation and damage.

/// How many entries the plane cache has per car (`+0xf2 + i·8` up to `+0x2b2`; `+0x2b4 + i·4` up to
/// `+0x394`).
pub const PLANES_PER_CAR: usize = 0x38;

/// Side of the broad phase (`0x808` `u` on each axis, at the positions of the previous step).
pub const TRIAGE: i32 = 0x808;

/// `DAT_00a18b90`: the shift of the sum of magnitudes (`0x484215`: `−8`).
pub const SUM_DISPLACEMENT: i32 = -8;

/// A cached separating plane (`+0xf2 + i·8`, `+0x2b4 + i·4`, `+0x394 + i·4`), in the owner's frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlaneInCache {
    /// The normal (`±0x1000` on one axis).
    pub normal: [i16; 3],
    /// The distance of the face.
    pub distance: i32,
    /// The step in which it was found (`DAT_004bc828`).
    pub this_step: i32,
}

/// The body box (`body+0xcc..0xd6`): `[x min, x max, y min, y max, z min, z max]`.
pub type BodyBounds = [i16; 6];

/// What the pair reads and writes of each car.
#[derive(Debug, Clone, PartialEq)]
pub struct CarInCollision {
    /// `+0x18`: position.
    pub pos: [i32; 3],
    /// `+0x48`: position of the previous step.
    pub prev: [i32; 3],
    /// `+0x30`: velocity.
    pub vel: [i32; 3],
    /// `+0x8c`: angular velocity.
    pub ang: [i32; 3],
    /// `+0xa4`: matrix (by rows).
    pub m: [i16; 9],
    /// `+0x8`: mass factor (`CarState::bias`).
    pub bias: i32,
    /// `+0x4ac`: sign of the direction.
    pub c4ac: i32,
    /// `+0x4b0`: touches from behind.
    pub c4b0: i16,
    /// `+0x4b2`.
    pub c4b2: i16,
    /// `+0x508`: contact state.
    pub c508: u8,
    /// `+0x50c`.
    pub c50c: i32,
    /// `+0x510`: hit in this step.
    pub c510: bool,
    /// `+0x512`: far (outside the collisions).
    pub far: bool,
    /// The body box.
    pub box_: BodyBounds,
    /// The plane cache, by index of the other car (`FUN_00421470` clears it).
    pub planes: [PlaneInCache; PLANES_PER_CAR],
}

impl CarInCollision {
    /// A car with an empty cache.
    pub fn new(box_: BodyBounds) -> Self {
        Self {
            pos: [0; 3],
            prev: [0; 3],
            vel: [0; 3],
            ang: [0; 3],
            m: [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000],
            bias: 0,
            c4ac: 0,
            c4b0: 0,
            c4b2: 0,
            c508: 0,
            c50c: 0,
            c510: false,
            far: false,
            box_,
            planes: [PlaneInCache::default(); PLANES_PER_CAR],
        }
    }
}

/// What a collision passes to damage, sparks and sound (`FUN_0047bc20`, `FUN_0047b820`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shock {
    /// Car `P` (not the owner of the plane) and `Q` (the owner), list indices.
    pub p: usize,
    pub q: usize,
    /// The contact point in the frames of `P` and `Q`, and the intensity (sum of magnitudes `>>
    /// 8`): the arguments of the two `FUN_0047bc20`.
    pub damage_p: [i32; 3],
    pub damage_q: [i32; 3],
    pub damage_intensity: i32,
    /// The impulse (`j·0x1400 >> 13`), the point and the mean velocity for the sparks
    /// (`FUN_0047b820`).
    pub impulse: i32,
    pub spark_point: [i32; 3],
    pub spark_speed: [i32; 3],
    /// `P+0x30..0x38 − Q+0x30..0x38` after the impulse of this pair (the collision sound,
    /// `0x481bad..0x481bdc`).
    pub relative_speed: [i32; 3],
    /// `P+0x18..0x20` at that moment (the sound plays at its `>> 6`).
    pub position_p: [i32; 3],
}

/// The report of a step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CollisionReport {
    /// `DAT_00a18c64`: pairs that passed the broad phase.
    pub pairs_near: u32,
    /// Collisions with a response.
    pub shocks: Vec<Shock>,
    /// The damage requests (`FUN_0047bc20`), in the game's order: that of `P` and then that of `Q`
    /// for each pair in contact.
    pub damage: Vec<ShockDamage>,
}

/// A damage request (`FUN_0047bc20(car, body, point, force)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShockDamage {
    /// Index of the car in the list.
    pub car: usize,
    /// The contact point in the frame of that car.
    pub point: [i32; 3],
    /// The force: the sum of magnitudes of the relative velocity `>> 8`.
    pub force: i32,
}

/// `FUN_0047b7f0`: clamps to `[−0x8000, 0x7fff]`.
fn hold(v: i32) -> i32 {
    v.clamp(-0x8000, 0x7fff)
}

/// The game's division `a / b + ((a % b) >> 31)`. With `b == 0` the game would crash; here it gives
/// 0.
fn div(a: i32, b: i32) -> i32 {
    if b == 0 {
        return 0;
    }
    a.wrapping_div(b).wrapping_add(a.wrapping_rem(b) >> 31)
}

/// The 8 corners of the box (`DAT_004b2120`).
fn corners(c: &BodyBounds) -> [[i32; 3]; 8] {
    let [cc, ce, d0, d2, d4, d6] = c.map(i32::from);
    [
        [cc, d0, d4],
        [ce, d0, d4],
        [cc, d0, d6],
        [ce, d0, d6],
        [cc, d2, d4],
        [ce, d2, d4],
        [cc, d2, d6],
        [ce, d2, d6],
    ]
}

fn m(c: &CarInCollision, k: usize) -> i32 {
    i32::from(c.m[k])
}

/// The separating plane of one of the passes: the corners of `from` in the frame of `at`, with
/// their outcodes.
fn separator_plane(
    box_of: &BodyBounds,
    box_in: &BodyBounds,
    line: impl Fn(usize, [i32; 3]) -> i32,
) -> (Option<([i16; 3], i32)>, bool) {
    let [cc, ce, d0, d2, d4, d6] = box_in.map(i32::from);
    let mut o = [0u32; 6];
    for (k, e) in corners(box_of).iter().enumerate() {
        let x = hold(line(0, *e)) as i16 as i32;
        let y = hold(line(1, *e)) as i16 as i32;
        let z = hold(line(2, *e)) as i16 as i32;
        let bit = 1u32 << k;
        if x < cc {
            o[0] |= bit;
        } else if ce < x {
            o[1] |= bit;
        }
        if y < d0 {
            o[2] |= bit;
        } else if d2 < y {
            o[3] |= bit;
        }
        if z < d4 {
            o[4] |= bit;
        } else if d6 < z {
            o[5] |= bit;
        }
    }
    let plane = if o[0] == 0xff {
        Some(([-0x1000, 0, 0], -cc))
    } else if o[1] == 0xff {
        Some(([0x1000, 0, 0], ce))
    } else if o[2] == 0xff {
        Some(([0, -0x1000, 0], -d0))
    } else if o[3] == 0xff {
        Some(([0, 0x1000, 0], d2))
    } else if o[4] == 0xff {
        Some(([0, 0, -0x1000], -d4))
    } else if o[5] == 0xff {
        Some(([0, 0, 0x1000], d6))
    } else {
        None
    };
    let partial = plane.is_none() && (o[0] | o[1] | o[2] | o[3] | o[4] | o[5]) != 0xff;
    (plane, partial)
}

/// The edge test: the three faces of the box of `b` turned towards `a`, in the chosen frame,
/// clipped against the box of `a`.
fn edge_test(a: &CarInCollision, b: &CarInCollision) -> bool {
    let i16v = |v: i32| v as i16 as i32;
    // The faces of `b` turned towards `a`: the current position.
    let r: [i32; 3] = std::array::from_fn(|k| i16v((a.pos[k].wrapping_sub(b.pos[k])) >> 6));
    let col = |c: &CarInCollision, j: usize, v: [i32; 3]| {
        (m(c, j) * v[0] + m(c, 3 + j) * v[1] + m(c, 6 + j) * v[2]) >> 12
    };
    let [bcc, bce, bd0, bd2, bd4, bd6] = b.box_.map(i32::from);
    let x = if (col(b, 0, r) as i16) < 1 { bcc } else { bce };
    let y = if (col(b, 1, r) as i16) > 0 { bd2 } else { bd0 };
    let z = if (col(b, 2, r) as i16) > 0 { bd6 } else { bd4 };
    let vertices: [[i32; 3]; 12] = [
        [x, bd0, bd4],
        [x, bd2, bd4],
        [x, bd2, bd6],
        [x, bd0, bd6],
        [bcc, y, bd4],
        [bce, y, bd4],
        [bce, y, bd6],
        [bcc, y, bd6],
        [bcc, bd0, z],
        [bce, bd0, z],
        [bce, bd2, z],
        [bcc, bd2, z],
    ];
    // The frame of `a`: its columns and the position of `b` in it.
    let c0 = [m(a, 0), m(a, 3), m(a, 6)];
    let c1 = [m(a, 1), m(a, 4), m(a, 7)];
    let c2 = [m(a, 2), m(a, 5), m(a, 8)];
    let neg = |c: [i32; 3]| c.map(|v| (v as i16).wrapping_neg() as i32);
    let r2: [i32; 3] = std::array::from_fn(|k| i16v((b.pos[k].wrapping_sub(a.pos[k])) >> 6));
    let dot = |c: [i32; 3], v: [i32; 3]| (c[0] * v[0] + c[1] * v[1] + c[2] * v[2]) >> 12;
    let s13 = dot(c0, r2) as i16;
    let s22 = dot(c1, r2) as i16;
    let s30 = dot(c2, r2) as i16;
    let abs13 = i32::from(s13.wrapping_abs());
    let abs30 = i32::from(s30.wrapping_abs());
    let (s13, s22, s30) = (i32::from(s13), i32::from(s22), i32::from(s30));
    let [cc, ce, d0, d2, d4, d6] = a.box_.map(i32::from);
    let (rx, ry, rz, lim): ([i32; 3], [i32; 3], [i32; 3], [i32; 5]);
    let (pad_pos, pad_neg) = (
        (c0, c2, c1, [cc, ce, d4, d6, d2]),
        (c0, c2, neg(c1), [cc, ce, d4, d6, -d0]),
    );
    let choose = |top: bool, low: bool, other: ([i32; 3], [i32; 3], [i32; 3], [i32; 5])| {
        if top {
            pad_pos
        } else if low {
            pad_neg
        } else {
            other
        }
    };
    let choice = if (s13 == 0 || div(d6 << 12, ce) < div(s30 << 12, abs13))
        && (ce.wrapping_mul(2) as i16 as i32) <= s30
    {
        choose(
            (s30 == 0 || div(d2 << 12, -d4) < div(s22 << 12, abs30)) && s22 >= 0,
            (s30 == 0 || div(s22 << 12, abs30) < div(d0 << 12, -d4)) && s22 < 1,
            (c1, c0, c2, [d0, d2, cc, ce, d6]),
        )
    } else if (s13 == 0 || div(s30 << 12, abs13) < div(d4 << 12, ce))
        && s30 <= (cc.wrapping_mul(2) as i16 as i32)
    {
        choose(
            (s30 == 0 || div(d2 << 12, d6) < div(s22 << 12, abs30)) && s22 >= 0,
            (s30 == 0 || div(s22 << 12, abs30) < div(d0 << 12, d6)) && s22 < 1,
            (c1, c0, neg(c2), [d0, d2, cc, ce, -d4]),
        )
    } else if s13 < 1 {
        choose(
            (s13 == 0 || div(d2 << 12, ce) < div(s22 << 12, abs13)) && s22 >= 0,
            (s13 == 0 || div(s22 << 12, abs13) < div(d0 << 12, ce)) && s22 < 1,
            (c1, c2, neg(c0), [d0, d2, d4, d6, -cc]),
        )
    } else {
        choose(
            (s13 == 0 || div(d2 << 12, -cc) < div(s22 << 12, abs13)) && s22 >= 0,
            (s13 == 0 || div(s22 << 12, abs13) < div(d0 << 12, -cc)) && s22 < 1,
            (c1, c2, c0, [d0, d2, d4, d6, ce]),
        )
    };
    (rx, ry, rz, lim) = choice;
    // The 12 vertices: to the world through `b`, plus `(b − a)` in `i16`, and to the chosen frame.
    let t: [i32; 3] = std::array::from_fn(|k| (b.pos[k].wrapping_sub(a.pos[k])) >> 6);
    let v: Vec<[i32; 3]> = vertices
        .iter()
        .map(|p| {
            let w: [i32; 3] = std::array::from_fn(|k| {
                let world = hold((m(b, 3 * k) * p[0] + m(b, 3 * k + 1) * p[1] + m(b, 3 * k + 2) * p[2]) >> 12);
                (world as i16).wrapping_add(t[k] as i16) as i32
            });
            [
                hold((rx[0] * w[0] + rx[1] * w[1] + rx[2] * w[2]) >> 12) as i16 as i32,
                hold((ry[0] * w[0] + ry[1] * w[1] + ry[2] * w[2]) >> 12) as i16 as i32,
                hold((rz[0] * w[0] + rz[1] * w[1] + rz[2] * w[2]) >> 12) as i16 as i32,
            ]
        })
        .collect();
    let [l0, l1, l2, l3, l8] = lim;
    // The clip by plane `L8`, closed polygon (the previous of 0 is 11).
    let mut ex: Vec<i32> = Vec::new();
    let mut ey: Vec<i32> = Vec::new();
    let mut ant = v[11];
    for p in &v {
        let z = p[2];
        if l8 < z {
            if ant[2] <= l8 {
                let den = z - ant[2];
                ex.push(div((ant[0] - p[0]).wrapping_mul(z - l8), den) + p[0]);
                ey.push(div((ant[1] - p[1]).wrapping_mul(z - l8), den) + p[1]);
            }
        } else if l8 < ant[2] {
            let den = ant[2] - z;
            ex.push(p[0] - div((ant[0] - p[0]).wrapping_mul(z - l8), den));
            ey.push(p[1] - div((ant[1] - p[1]).wrapping_mul(z - l8), den));
        }
        ant = *p;
    }
    if ex.is_empty() {
        return false;
    }
    // The segments between the cut points (the pair of `i` is `i ^ 1`) against the rectangle.
    let (mut inside, mut above, mut below) = (false, false, false);
    let mut classify = |c: i32| {
        if c < l0 || l1 < c {
            if l1 < c {
                above = true;
            } else if c < l0 {
                below = true;
            }
        } else {
            inside = true;
        }
    };
    for i in 0..ex.len() {
        let pair = ((i as i32 - 1) as u32 & 1) as usize + (i >> 1) * 2;
        let (xp, yp) = (ex.get(pair).copied().unwrap_or(0), ey.get(pair).copied().unwrap_or(0));
        let (xi, yi) = (ex[i], ey[i]);
        if yi < l2 {
            if l3 <= yp {
                classify(xi - div((yi - l3).wrapping_mul(xp - xi), yp - yi));
            }
            if l2 <= yp {
                classify(xi - div((yi - l2).wrapping_mul(xp - xi), yp - yi));
            }
        } else if yi < l3 {
            classify(xi);
        } else {
            if yp < l2 {
                classify(div((yi - l2).wrapping_mul(xp - xi), yi - yp) + xi);
            }
            if yp < l3 {
                classify(div((yi - l3).wrapping_mul(xp - xi), yi - yp) + xi);
            }
        }
    }
    inside || (above && below)
}

/// `FUN_00452c40`: `a × b >> 12`.
fn cross(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [
        (b[2].wrapping_mul(a[1]).wrapping_sub(b[1].wrapping_mul(a[2]))) >> 12,
        (a[2].wrapping_mul(b[0]).wrapping_sub(b[2].wrapping_mul(a[0]))) >> 12,
        (b[1].wrapping_mul(a[0]).wrapping_sub(b[0].wrapping_mul(a[1]))) >> 12,
    ]
}

/// The pair, `FUN_0047ddd0(a, b, i, j)`. Returns the collision with a response, if any.
pub fn pair(
    cars: &mut [CarInCollision],
    i: usize,
    j: usize,
    this_step: i32,
    rel: &mut CollisionReport,
) -> Option<Shock> {
    // 1. The broad phase: the positions of the previous step.
    {
        let (a, b) = (&cars[i], &cars[j]);
        for k in 0..3 {
            let d = b.prev[k].wrapping_sub(a.prev[k]);
            if ((d >> 6) ^ (d >> 31)).wrapping_sub(d >> 31) >= TRIAGE {
                return None;
            }
        }
    }
    rel.pairs_near += 1;
    // 2. The separating planes in both directions.
    let (plane_ab, partial_ab, plane_ba, partial_ba) = {
        let (a, b) = (&cars[i], &cars[j]);
        let r: [i32; 3] = std::array::from_fn(|k| ((a.prev[k].wrapping_sub(b.prev[k])) >> 6) as i16 as i32);
        // The columns of `b` against `r`.
        let t: [i32; 3] =
            std::array::from_fn(|c| (m(b, c) * r[0] + m(b, 3 + c) * r[1] + m(b, 6 + c) * r[2]) >> 12);
        // `M = Bᵀ·A` (`0x47e153..0x47e20c`), stored in `i16`.
        let comp: [i32; 9] = std::array::from_fn(|k| {
            let (lr, c) = (k / 3, k % 3);
            (((m(a, c) * m(b, lr) + m(a, 3 + c) * m(b, 3 + lr) + m(a, 6 + c) * m(b, 6 + lr)) >> 12) as i16)
                as i32
        });
        // Pass 1: the corners of `a` in `b` (`x = M·c + t`).
        let (p1, q1) = separator_plane(&a.box_, &b.box_, |e, c| {
            ((comp[3 * e] * c[0] + comp[3 * e + 1] * c[1] + comp[3 * e + 2] * c[2]) >> 12) + t[e]
        });
        // Pass 2: the corners of `b` in `a` (`x = Mᵀ·c + Mᵀ·(−t)`, each with its own `>> 12`).
        let tn = t.map(i32::wrapping_neg);
        let (p2, q2) = separator_plane(&b.box_, &a.box_, |e, c| {
            ((comp[e] * c[0] + comp[3 + e] * c[1] + comp[6 + e] * c[2]) >> 12)
                + ((comp[e] * tn[0] + comp[3 + e] * tn[1] + comp[6 + e] * tn[2]) >> 12)
        });
        (p1, q1, p2, q2)
    };
    if let Some((normal, distance)) = plane_ab {
        cars[j].planes[i] = PlaneInCache { normal, distance, this_step };
    }
    if let Some((normal, distance)) = plane_ba {
        cars[i].planes[j] = PlaneInCache { normal, distance, this_step };
    }
    if plane_ab.is_some() || plane_ba.is_some() {
        return None;
    }
    // 3. No corner inside: the edge test.
    let partial = partial_ab || partial_ba;
    if !partial && !edge_test(&cars[i], &cars[j]) {
        return None;
    }
    // 4. The response, with the most recent plane; `q` is the owner, `p` the other.
    let (p, q, plane) = if cars[i].planes[j].this_step < cars[j].planes[i].this_step {
        (i, j, cars[j].planes[i])
    } else {
        (j, i, cars[i].planes[j])
    };
    response(cars, p, q, plane, rel)
}

fn response(
    cars: &mut [CarInCollision],
    p: usize,
    q: usize,
    plane: PlaneInCache,
    step_rel: &mut CollisionReport,
) -> Option<Shock> {
    let n = plane.normal.map(i32::from);
    let mut dist = plane.distance;
    let (cp, cq) = (cars[p].clone(), cars[q].clone());
    // The contact point: the weighted corners of `P` past the plane.
    let rel: [i32; 3] = std::array::from_fn(|k| (cp.pos[k].wrapping_sub(cq.pos[k])) >> 6);
    let mut acc = [0i32; 3];
    let mut weight = 0i32;
    for e in corners(&cp.box_) {
        let w: [i32; 3] = std::array::from_fn(|k| {
            let v = hold((m(&cp, 3 * k) * e[0] + m(&cp, 3 * k + 1) * e[1] + m(&cp, 3 * k + 2) * e[2]) >> 12);
            v.wrapping_add(rel[k]) as i16 as i32
        });
        let l: [i32; 3] = std::array::from_fn(|c| {
            hold((m(&cq, c) * w[0] + m(&cq, 3 + c) * w[1] + m(&cq, 6 + c) * w[2]) >> 12) as i16 as i32
        });
        let d = (l[0] * n[0] + l[1] * n[1] + l[2] * n[2]) >> 12;
        if d < dist {
            let pen = dist.wrapping_sub(d);
            for k in 0..3 {
                acc[k] = acc[k].wrapping_add(e[k].wrapping_mul(pen));
            }
            weight = weight.wrapping_add(pen);
        }
    }
    if weight <= 0 {
        return None;
    }
    let acc = acc.map(|v| div(v, weight));
    // The damage intensity: the sum of magnitudes of the relative velocity `>> 8` (`DAT_00a18b90`).
    let sum = (0..3).fold(0i32, |s, k| s.wrapping_add(cp.vel[k].wrapping_sub(cq.vel[k]).wrapping_abs()));
    let intensity = if SUM_DISPLACEMENT < 0 {
        sum >> (-SUM_DISPLACEMENT)
    } else {
        sum << SUM_DISPLACEMENT
    };
    // The point in the frame of `Q`, with `>> 12` per term.
    let rel16: [i32; 3] = rel.map(|v| v as i16 as i32);
    let pw: [i32; 3] = std::array::from_fn(|k| {
        rel16[k] + ((m(&cp, 3 * k) * acc[0] + m(&cp, 3 * k + 1) * acc[1] + m(&cp, 3 * k + 2) * acc[2]) >> 12)
    });
    let damage_q: [i32; 3] = std::array::from_fn(|c| {
        ((m(&cq, c) * pw[0]) >> 12) + ((m(&cq, 3 + c) * pw[1]) >> 12) + ((m(&cq, 6 + c) * pw[2]) >> 12)
    });
    step_rel.damage.push(ShockDamage { car: p, point: acc, force: intensity });
    step_rel.damage.push(ShockDamage { car: q, point: damage_q, force: intensity });
    dist = dist.wrapping_sub((n[0] * damage_q[0] + damage_q[1] * n[1] + damage_q[2] * n[2]) >> 12);
    // The arm of `P` in the world and the normal in the world (`FUN_00453120`).
    let arm_p: [i32; 3] = std::array::from_fn(|k| {
        (m(&cp, 3 * k) * acc[0] + m(&cp, 3 * k + 1) * acc[1] + m(&cp, 3 * k + 2) * acc[2]) >> 12
    });
    let nw: [i32; 3] = std::array::from_fn(|k| {
        (((m(&cq, 3 * k) * n[0] + m(&cq, 3 * k + 1) * n[1] + m(&cq, 3 * k + 2) * n[2]) >> 12) as i16) as i32
    });
    let sep: [i32; 3] = nw.map(|v| v.wrapping_mul(dist) >> 12);
    let arm_q: [i32; 3] = std::array::from_fn(|k| rel[k].wrapping_add(arm_p[k]).wrapping_add(sep[k]));
    // The separation.
    for k in 0..3 {
        cars[p].pos[k] = cars[p].pos[k].wrapping_add(sep[k].wrapping_mul(0x20));
        cars[q].pos[k] = cars[q].pos[k].wrapping_add(sep[k].wrapping_mul(-0x20));
    }
    // The impulse.
    let ra = cross(cp.ang, arm_p);
    let rb = cross(cq.ang, arm_q);
    let (pb, qb) = (cp.bias, cq.bias);
    let vn = (0..3).fold(0i32, |s, k| {
        let v = cp.vel[k]
            .wrapping_sub(cq.vel[k])
            .wrapping_sub(rb[k].wrapping_mul(qb) >> 0x12)
            .wrapping_add(ra[k].wrapping_mul(pb) >> 0x12);
        s.wrapping_add(v.wrapping_mul(nw[k]))
    }) >> 12;
    let ca = cross(nw, arm_p);
    let cb = cross(nw, arm_q);
    let q2 = |v: [i32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) >> 12;
    let den = ((q2(ca).wrapping_mul(pb) >> 0x12) + 0x2000 + (q2(cb).wrapping_mul(qb) >> 0x12)) >> 1;
    let j = div(vn.wrapping_shl(12), den);
    if j >= 0 {
        return None;
    }
    let impulse = j.wrapping_mul(0x1400) >> 0xd;
    let spark_point: [i32; 3] =
        std::array::from_fn(|k| ((cp.pos[k].wrapping_add(sep[k].wrapping_mul(0x20))) >> 6) + arm_p[k] - (sep[k] >> 1));
    let spark_speed: [i32; 3] = std::array::from_fn(|k| cp.vel[k].wrapping_add(cq.vel[k]) >> 1);
    let dv: [i32; 3] = nw.map(|v| v.wrapping_mul(impulse) >> 12);
    for k in 0..3 {
        cars[q].vel[k] = cars[q].vel[k].wrapping_add(dv[k]);
        cars[p].vel[k] = cars[p].vel[k].wrapping_sub(dv[k]);
    }
    // The touch from behind: the impulse component on the front axis of each one.
    let front = |c: &CarInCollision| (m(c, 2) * dv[0] + m(c, 5) * dv[1] + m(c, 8) * dv[2]) >> 12;
    let mut fp = front(&cp);
    let mut fq = front(&cq);
    if cp.c4ac > 0 {
        fp = -fp;
    }
    if cq.c4ac < 0 {
        fq = -fq;
    }
    if fp < 0 {
        cars[p].c4b0 = cars[p].c4b0.wrapping_add(1);
        cars[p].c4b2 = 0;
    }
    if fq < 0 {
        cars[q].c4b0 = cars[q].c4b0.wrapping_add(1);
        cars[q].c4b2 = 0;
    }
    // The rotation.
    let spin = |dv: [i32; 3], b: [i32; 3], bias: i32| -> [i32; 3] {
        [
            div((dv[1].wrapping_mul(b[2]).wrapping_sub(dv[2].wrapping_mul(b[1]))).wrapping_mul(0x40), bias),
            div((dv[2].wrapping_mul(b[0]).wrapping_sub(dv[0].wrapping_mul(b[2]))).wrapping_mul(0x40), bias),
            div((dv[0].wrapping_mul(b[1]).wrapping_sub(dv[1].wrapping_mul(b[0]))).wrapping_mul(0x40), bias),
        ]
    };
    let gq = spin(dv, arm_q, qb);
    let gp = spin(dv, arm_p, pb);
    for k in 0..3 {
        cars[q].ang[k] = cars[q].ang[k].wrapping_add(gq[k]);
        cars[p].ang[k] = cars[p].ang[k].wrapping_sub(gp[k]);
    }
    // The flags.
    for c in [p, q] {
        let k = &mut cars[c];
        k.c510 = true;
        if k.c508 == 0 {
            k.c50c = 0xf;
        }
        k.c508 = 5;
    }
    let relative_speed: [i32; 3] =
        std::array::from_fn(|k| cars[p].vel[k].wrapping_sub(cars[q].vel[k]));
    Some(Shock {
        p,
        q,
        damage_p: acc,
        damage_q,
        damage_intensity: intensity,
        impulse,
        spark_point,
        spark_speed,
        relative_speed,
        position_p: cars[p].pos,
    })
}

/// `CarCollisions` (`0x481d70`): `+0x510 = 0` in the cars that are not far, and each pair `(i, j >
/// i)` without `+0x512` goes to [`pair`].
pub fn car_collisions(cars: &mut [CarInCollision], this_step: i32) -> CollisionReport {
    let mut rel = CollisionReport::default();
    for c in cars.iter_mut() {
        if !c.far {
            c.c510 = false;
        }
    }
    let n = cars.len();
    for i in 0..n.saturating_sub(1) {
        if cars[i].far {
            continue;
        }
        for j in i + 1..n {
            if cars[j].far {
                continue;
            }
            if let Some(c) = pair(cars, i, j, this_step, &mut rel) {
                rel.shocks.push(c);
            }
        }
    }
    rel
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX_: BodyBounds = [-156, 156, -49, 84, -318, 439];

    fn car(z_u: i32) -> CarInCollision {
        let mut c = CarInCollision::new(BOX_);
        c.pos = [0, 0, z_u * 64];
        c.prev = c.pos;
        c.bias = 0x400;
        c
    }

    fn run_step(cs: &mut [CarInCollision], n: i32) -> CollisionReport {
        for c in cs.iter_mut() {
            c.prev = c.pos;
            for k in 0..3 {
                c.pos[k] += c.vel[k];
            }
        }
        car_collisions(cs, n)
    }

    #[test]
    fn far_nor_passes_triage() {
        let mut cs = vec![car(0), car(0x808)];
        let r = car_collisions(&mut cs, 1);
        assert_eq!(r.pairs_near, 0);
        assert!(r.shocks.is_empty());
    }

    #[test]
    fn separated_keep_plane_and_do_not_match() {
        let mut cs = vec![car(0), car(1500)];
        let r = car_collisions(&mut cs, 7);
        assert_eq!(r.pairs_near, 1);
        assert!(r.shocks.is_empty());
        assert_eq!(cs[1].planes[0], PlaneInCache { normal: [0, 0, -0x1000], distance: 318, this_step: 7 });
        assert_eq!(cs[0].planes[1], PlaneInCache { normal: [0, 0, 0x1000], distance: 439, this_step: 7 });
        assert!(!cs[0].c510 && !cs[1].c510);
    }

    #[test]
    fn of_front_match_separate_if_and_bounce() {
        let mut cs = vec![car(1200), car(0)];
        cs[1].vel = [0, 0, 40 * 64];
        cs[1].c4ac = 40;
        let mut shocks = 0;
        for n in 1..40 {
            let r = run_step(&mut cs, n);
            shocks += r.shocks.len();
            if !r.shocks.is_empty() {
                assert!(cs[0].c510 && cs[1].c510);
                assert_eq!((cs[0].c508, cs[1].c508), (5, 5));
                break;
            }
        }
        assert_eq!(shocks, 1, "one collision");
        assert!(cs[1].vel[2] < 40 * 64, "the one behind slows down: {:?}", cs[1].vel);
        assert!(cs[0].vel[2] > 0, "the one in front is pushed: {:?}", cs[0].vel);
        assert_eq!(cs[0].vel[2] + cs[1].vel[2], 40 * 64, "the impulse keeps the sum");
        let d = (cs[0].pos[2] - cs[1].pos[2]) >> 6;
        assert!(d > 0, "the one in front stays in front: {d}");
        assert_eq!((cs[0].c4b0, cs[1].c4b0), (0, 1));
    }

    #[test]
    fn from_side_pushes_to_side_and_makes_rotate() {
        let mut cs = vec![car(0), car(200)];
        cs[1].pos[0] = 700 * 64;
        cs[1].prev = cs[1].pos;
        cs[1].vel = [-30 * 64, 0, 0];
        let mut had = false;
        for n in 1..40 {
            if !run_step(&mut cs, n).shocks.is_empty() {
                had = true;
                break;
            }
        }
        assert!(had, "collided");
        assert!(cs[0].vel[0] < 0, "0 is pushed to -x: {:?}", cs[0].vel);
        assert!(cs[1].vel[0] > -30 * 64, "1 slows down: {:?}", cs[1].vel);
        assert!(cs[0].ang != [0; 3], "an off-centre touch makes it turn: {:?}", cs[0].ang);
    }
}
