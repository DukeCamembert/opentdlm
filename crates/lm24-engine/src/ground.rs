//! Track ground geometry: the plane of each face and the contact of a segment with that plane, as
//! used by the physics (the 4 wheel contacts of `CarDynamics`).
//!
//! `WheelGroundContact` (`0x442250`, called 4 times by `CarUpdateBodyAi` `0x430760` and by
//! `CarUpdateBodyPlayer` `0x43a6a0`) uses no ray: it takes two points (A above, B below) and tests
//! the segment A→B against the plane of a face, then checks that the crossing is inside the
//! triangle.
//!
//! Pure geometry, already in world space: [`crate::world`] fills it from the `.trk`.

/// File units per world unit: the engine does `SAR 0xc` (`>> 12`). Scale of the normal and of the
/// plane's `d`.
pub const UNITS_PER_WORLD: f32 = 4096.0;

/// Scale of the crossing parameter: `0x1000` (the engine stores `t` in 12-bit fixed point).
pub const PARAMETER_SCALE: f32 = 4096.0;

/// Gate `from ≥ 4` → nothing (the upper point is too high).
pub const WINDOW_ABOVE: f32 = 4.0;

/// Gate `from` and `db` both `< −3` → nothing (the whole segment is below the plane).
pub const BELOW_WINDOW: f32 = -3.0;

/// A plane `n·x = d`, with a unit normal and everything in world units (the file has the four
/// values in 12-bit fixed point).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    /// The unit normal.
    pub normal: [f32; 3],
    /// The plane offset, in world units.
    pub d: f32,
}

impl Plane {
    /// Reads the 4 raw `i16` of the face record (`+0x04..+0x0B`: `n.x`, `n.y`, `n.z`, `d`) and
    /// divides by 4096.
    pub fn da_q12(plane: [i16; 4]) -> Self {
        Self {
            normal: [
                plane[0] as f32 / UNITS_PER_WORLD,
                plane[1] as f32 / UNITS_PER_WORLD,
                plane[2] as f32 / UNITS_PER_WORLD,
            ],
            d: plane[3] as f32 / UNITS_PER_WORLD,
        }
    }

    /// Signed distance from a point to the plane (`n·p − d`): positive on the side of the normal.
    pub fn distance(&self, p: [f32; 3]) -> f32 {
        self.normal[0] * p[0] + self.normal[1] * p[1] + self.normal[2] * p[2] - self.d
    }

    /// The same plane moved by the origin of a tile: `d' = d + n·origin`. Turns the cell-local
    /// plane of the file into world space; the normal does not change.
    pub fn shifted(&self, origin: [f32; 3]) -> Self {
        Self {
            normal: self.normal,
            d: self.d
                + self.normal[0] * origin[0]
                + self.normal[1] * origin[1]
                + self.normal[2] * origin[2],
        }
    }

    /// Whether the plane is well formed (unit normal), with a 2 % tolerance.
    pub fn unit_normal(&self) -> bool {
        let n2 = self.normal[0] * self.normal[0]
            + self.normal[1] * self.normal[1]
            + self.normal[2] * self.normal[2];
        (n2 - 1.0).abs() < 0.02
    }
}

/// Local geometry of a face as the `.trk` stores it, for the car response `FUN_00474f60` (`off =
/// −corner − pos_object_u + pos_body_u`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriangleLocation {
    /// The 3 vertices local to the cell, in `i16` (12-bit fixed point = `u`), as the game stores
    /// them (8 B per vertex, `mesh+0x54`).
    pub vertices: [[i16; 3]; 3],
    /// Position of the track object in `u` (`cell+0x20/0x28`), from
    /// `TrkFile::cell_position_in_game`. `None` if the `.trk` does not give it.
    pub pos_object_u: Option<[i32; 3]>,
}

/// A mesh face ready for contact: 3 world vertices, world plane and material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundTriangle {
    /// The 3 vertices, in world space.
    pub vertices: [[f32; 3]; 3],
    /// The 3 indices in [`crate::world::Cell::vertices`] (for drawing).
    pub indices: [u32; 3],
    /// The plane in world space.
    pub plane: Plane,
    /// The raw plane of the file (local to the cell, 12 bits).
    pub plane_q12: [i16; 4],
    /// `+0x10` of the face = 0-based index of the material record in the `.trk` table.
    pub material: i32,
    /// Byte `+0x03` of the material record, the code `WheelGroundContact` reads (0..11 in the
    /// `.trk` files). `0` if the material index does not resolve.
    pub material_code: u8,
    /// Byte `+0x0D` of the face (bits `0..4` = code, `0x20` = wrap, `0x80` = no back-face culling).
    pub flags: u8,
    /// Index of the face in the cell mesh.
    pub face: usize,
    /// The `u16` at `+0x0E` of the face: the path node (`DAT_006c1ab4`) the face belongs to.
    /// `CarTrackProgress` (`0x47ce60`) copies it to `+0x540` of the car. `0` in synthetic
    /// triangles.
    pub face_node: u16,
    /// Local vertices and object position (`None` in synthetic triangles).
    pub local: Option<TriangleLocation>,
}

impl GroundTriangle {
    /// The centre of the triangle (mean of the 3 vertices).
    pub fn center(&self) -> [f32; 3] {
        let mut c = [0.0f32; 3];
        for v in &self.vertices {
            for k in 0..3 {
                c[k] += v[k] / 3.0;
            }
        }
        c
    }

    /// Whether point `p` is inside the triangle (edges included): "same side" test of the three
    /// edges, with the plane normal.
    pub fn contain(&self, p: [f32; 3]) -> bool {
        const TOL: f32 = 1e-4;
        let n = self.plane.normal;
        let [v0, v1, v2] = self.vertices;
        // A degenerate triangle (zero area) would pass the same-side test for any point, so it is
        // rejected.
        let c = cross(sub(v1, v0), sub(v2, v0));
        if dot(c, c) < 1e-18 {
            return false;
        }
        let d0 = dot(cross(sub(v1, v0), sub(p, v0)), n);
        let d1 = dot(cross(sub(v2, v1), sub(p, v1)), n);
        let d2 = dot(cross(sub(v0, v2), sub(p, v2)), n);
        (d0 >= -TOL && d1 >= -TOL && d2 >= -TOL) || (d0 <= TOL && d1 <= TOL && d2 <= TOL)
    }
}

/// The result of a contact: point, plane and crossing parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundContact {
    /// The contact point in world space (`A + t·(B − A)`).
    pub point: [f32; 3],
    /// The plane of the face hit (world space).
    pub plane: Plane,
    /// The crossing parameter (`da/(from − db)`), in `0..=1`.
    pub t: f32,
    /// The same in 12 bits, as the engine computes it.
    pub t_q12: i32,
    /// Signed distance from point A to the plane.
    pub from: f32,
    /// Signed distance from point B to the plane.
    pub db: f32,
    /// Index of the face in the tested list.
    pub face: usize,
    /// Material index (0-based) of the face.
    pub material: i32,
    /// Material code (`+0x03` of the record).
    pub material_code: u8,
    /// The raw normal of the face (`plane_q12[0..3]`), which `CarUpdateBodyPlayer` rotates by `Mᵀ`;
    /// exact, without going through the `f32` plane.
    pub normal_q12: [i16; 3],
}

/// `a + t·(b − a)`.
fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + t * (b[0] - a[0]),
        a[1] + t * (b[1] - a[1]),
        a[2] + t * (b[2] - a[2]),
    ]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The geometric `WheelGroundContact` (`0x442250`): tests the segment `a`→`b` against each
/// triangle, in list order, and returns the first one crossed. All points in world space; `a` is
/// the upper one.
pub fn wheel_contact(
    triangles: &[GroundTriangle],
    a: [f32; 3],
    b: [f32; 3],
) -> Option<GroundContact> {
    wheel_contact_with_face(triangles, a, b).0
}

/// The node (tile) that [`wheel_contact_with_face`] returns for a flat list of triangles. Not zero
/// because `0` means "empty cache" in [`ProbeCache`].
pub const LIST_NODE: u32 = 1;

/// The gates and the crossing for one face (the body of `WheelGroundContact`).
fn face_contact(tri: &GroundTriangle, a: [f32; 3], b: [f32; 3]) -> Option<GroundContact> {
    let from = tri.plane.distance(a);
    let db = tri.plane.distance(b);
    // The gates, in the original's order.
    if from >= WINDOW_ABOVE {
        return None;
    }
    if from < BELOW_WINDOW && db < BELOW_WINDOW {
        return None;
    }
    let denom = from - db;
    if denom == 0.0 {
        return None;
    }
    let t = from / denom;
    // The crossing must be on the segment (`0 ≤ t ≤ 1`): when `from` and `db` have the same sign
    // the plane is extrapolated.
    if !(0.0..=1.0).contains(&t) {
        return None;
    }
    let point = lerp(a, b, t);
    if !tri.contain(point) {
        return None;
    }
    Some(GroundContact {
        point,
        plane: tri.plane,
        t,
        t_q12: (t * PARAMETER_SCALE).round() as i32,
        from,
        db,
        face: tri.face,
        material: tri.material,
        material_code: tri.material_code,
        normal_q12: [tri.plane_q12[0], tri.plane_q12[1], tri.plane_q12[2]],
    })
}

/// Like [`wheel_contact`], but also returns which face was hit: `Some((node, face_index))` with
/// `node = `[`LIST_NODE`] and the index [`GroundTriangle::face`].
pub fn wheel_contact_with_face(
    triangles: &[GroundTriangle],
    a: [f32; 3],
    b: [f32; 3],
) -> (Option<GroundContact>, Option<(u32, u32)>) {
    for tri in triangles.iter() {
        if let Some(c) = face_contact(tri, a, b) {
            return (Some(c), Some((LIST_NODE, tri.face as u32)));
        }
    }
    (None, None)
}

/// Spatial index of the ground (for speed only): the triangle list split over a plan grid with
/// cells of [`GroundGrid::SIDE`] `E`. The result is the same as searching the whole list.
#[derive(Debug, Clone, Default)]
pub struct GroundGrid {
    /// How many triangles the indexed list had (so the index is not used with another list).
    n: usize,
    cells: std::collections::HashMap<(i32, i32), Vec<u32>>,
    boxes: Vec<[f32; 4]>,
}

impl GroundGrid {
    /// Side of an index cell, in `E`.
    pub const SIDE: f32 = 2.0;

    fn cell(v: f32) -> i32 {
        (v / Self::SIDE).floor() as i32
    }

    /// Indexes `ground` (the plan box of each triangle).
    pub fn new(ground: &[GroundTriangle]) -> Self {
        let mut cells: std::collections::HashMap<(i32, i32), Vec<u32>> = Default::default();
        let mut boxes = Vec::with_capacity(ground.len());
        for (i, t) in ground.iter().enumerate() {
            let xs = t.vertices.map(|v| v[0]);
            let zs = t.vertices.map(|v| v[2]);
            let cx = [
                xs.iter().copied().fold(f32::INFINITY, f32::min),
                xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                zs.iter().copied().fold(f32::INFINITY, f32::min),
                zs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            ];
            boxes.push(cx);
            for ix in Self::cell(cx[0])..=Self::cell(cx[1]) {
                for iz in Self::cell(cx[2])..=Self::cell(cx[3]) {
                    cells.entry((ix, iz)).or_default().push(i as u32);
                }
            }
        }
        GroundGrid {
            n: ground.len(),
            cells,
            boxes,
        }
    }

    /// The triangles of `ground` whose plan box touches the square `center ± radius` (in `x`/`z`),
    /// in list order. With another list (other size) it returns all of them.
    pub fn near(&self, ground: &[GroundTriangle], center: [f32; 3], radius: f32) -> Vec<GroundTriangle> {
        if self.n != ground.len() {
            return ground.to_vec();
        }
        let (x0, x1, z0, z1) = (center[0] - radius, center[0] + radius, center[2] - radius, center[2] + radius);
        let mut idx: Vec<u32> = Vec::new();
        for ix in Self::cell(x0)..=Self::cell(x1) {
            for iz in Self::cell(z0)..=Self::cell(z1) {
                if let Some(v) = self.cells.get(&(ix, iz)) {
                    idx.extend_from_slice(v);
                }
            }
        }
        idx.sort_unstable();
        idx.dedup();
        idx.into_iter()
            .filter(|&i| {
                let c = self.boxes[i as usize];
                c[1] >= x0 && c[0] <= x1 && c[3] >= z0 && c[2] <= z1
            })
            .map(|i| ground[i as usize])
            .collect()
    }
}

/// The cache of a probe (`DAT_006c98c0` tile / `DAT_006c98c4` face; in the car,
/// `car+0x2778..0x2794`). `node == 0` = empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProbeCache {
    /// The cached tile (`0` = empty).
    pub node: u32,
    /// The index of the cached face.
    pub face: u32,
    /// The node of the cached face ([`GroundTriangle::face_node`]), which `CarTrackProgress`
    /// (`0x47ce60`) reads into `+0x540`.
    pub face_node: u16,
}

/// The material gate of `WheelGroundContact` (`0x442250`): `code < 0x20 && DAT_004a7900[code] &
/// 0x18` → no contact. With `DAT_004a7900[c] = 1 << c`, only codes 3 and 4 are rejected.
pub fn wheel_material_blocks(code: u8) -> bool {
    lm24_data::car_contacts::wheel_material_blocks(code as i8)
}

/// The probe with a cache: if the cache is not empty, tries only that face; if it fails (or the
/// cache is empty), searches the whole list and stores the face found.
pub fn wheel_contact_with_cache(
    nodes: &[(u32, &[GroundTriangle])],
    cache: ProbeCache,
    a: [f32; 3],
    b: [f32; 3],
) -> (Option<GroundContact>, ProbeCache) {
    if cache.node != 0 {
        let tri = nodes
            .iter()
            .filter(|(node, _)| *node == cache.node)
            .flat_map(|(_, tris)| tris.iter())
            .find(|t| t.face as u32 == cache.face);
        if let Some(tri) = tri {
            if !wheel_material_blocks(tri.material_code) {
                if let Some(c) = face_contact(tri, a, b) {
                    return (Some(c), cache);
                }
            }
        }
    }
    // The same loop as [`wheel_contact_with_face`], also storing the face node.
    for (node, tris) in nodes {
        for tri in tris.iter() {
            if let Some(c) = face_contact(tri, a, b) {
                let new = ProbeCache {
                    node: *node,
                    face: tri.face as u32,
                    face_node: tri.face_node,
                };
                return (Some(c), new);
            }
        }
    }
    (None, cache)
}

/// The index `(cell position in u, mesh face) → triangle` of a ground list (only triangles with
/// [`TriangleLocation::pos_object_u`]). Links the result of the integer fallback to the list.
pub fn ground_index(ground: &[GroundTriangle]) -> std::collections::HashMap<([i32; 3], usize), usize> {
    let mut m = std::collections::HashMap::new();
    for (i, t) in ground.iter().enumerate() {
        if let Some(p) = t.local.and_then(|l| l.pos_object_u) {
            m.entry((p, t.face)).or_insert(i);
        }
    }
    m
}

/// The game's ground for the probes: the grid meshes (the fallback), the triangle list and the
/// index between them.
#[derive(Clone, Copy)]
pub struct GameGround<'a> {
    pub meshes: &'a lm24_data::resource_wheel::GridMeshes,
    pub ground: &'a [GroundTriangle],
    pub index: &'a std::collections::HashMap<([i32; 3], usize), usize>,
}

/// `E` → `u` (`× 4096`) of the probe points computed in `f32`; rounds.
fn to_u(p: [f32; 3]) -> [i32; 3] {
    p.map(|v| (v * UNITS_PER_WORLD).round() as i32)
}

/// The wheel probe as in the game (`CarUpdateBodyPlayer`/`CarUpdateBodyAi`, 4 times per car):
/// 1. with a full cache, `WheelGroundContact` (`0x442250`) tests only that face;
/// 2. otherwise (or if it fails) the fallback `WheelContactFallback` looks for the tile and the
///   face in the grid and fills the cache.
pub fn game_wheel_contact(
    s: &GameGround<'_>,
    cache: ProbeCache,
    a: [f32; 3],
    b: [f32; 3],
) -> (Option<GroundContact>, ProbeCache) {
    game_u_wheel_contact(s, cache, to_u(a), to_u(b))
}

/// [`game_wheel_contact`] with the probe points in integer `u`. The cached face and the fallback
/// use the original's integer maths.
pub fn game_u_wheel_contact(
    s: &GameGround<'_>,
    cache: ProbeCache,
    a: [i32; 3],
    b: [i32; 3],
) -> (Option<GroundContact>, ProbeCache) {
    game_contact(s, cache, a, b, false)
}

/// The body probe of `CarBuildPosePlayer`/`Ai` (`0x44158a..0x441620`): from `A = car.pos >> 6` to
/// `B = A − (0, 0x5c8, 0)`, with the cache `car+0x2798`/`+0x279c`.
pub fn game_body_probe(
    s: &GameGround<'_>,
    cache: ProbeCache,
    pos_raw: [i32; 3],
) -> (Option<GroundContact>, ProbeCache) {
    let a = pos_raw.map(|v| v >> 6);
    let b = [a[0], a[1] - crate::car_shadow::PROBE_U_RANGE, a[2]];
    game_contact(s, cache, a, b, true)
}

fn game_contact(
    s: &GameGround<'_>,
    cache: ProbeCache,
    a: [i32; 3],
    b: [i32; 3],
    body: bool,
) -> (Option<GroundContact>, ProbeCache) {
    let tri_of = |pos: [i32; 3], face: usize| s.index.get(&(pos, face)).and_then(|&i| s.ground.get(i));
    let a_e = a.map(|v| v as f32 / UNITS_PER_WORLD);
    let b_e = b.map(|v| v as f32 / UNITS_PER_WORLD);
    let contact = |tri: &GroundTriangle, point: [i32; 3], t: i32| GroundContact {
        point: point.map(|v| v as f32 / UNITS_PER_WORLD),
        plane: tri.plane,
        t: t as f32 / PARAMETER_SCALE,
        t_q12: t,
        from: tri.plane.distance(a_e),
        db: tri.plane.distance(b_e),
        face: tri.face,
        material: tri.material,
        material_code: tri.material_code,
        normal_q12: [tri.plane_q12[0], tri.plane_q12[1], tri.plane_q12[2]],
    };
    if cache.node != 0 {
        if let Some(cel) = s.meshes.cell_k(cache.node as usize - 1) {
            let face = cache.face as usize;
            if let Some(tri) = tri_of(cel.pos, face) {
                let block = wheel_material_blocks(tri.material_code);
                let h = if body {
                    lm24_data::resource_wheel::body_cache_face(cel.mesh, face, cel.pos, block, a, b)
                } else {
                    lm24_data::resource_wheel::cache_face(cel.mesh, face, cel.pos, block, a, b)
                };
                if let Some(h) = h {
                    return (Some(contact(tri, h.point, h.t)), cache);
                }
            }
        }
    }
    let Some(r) = s.meshes.resource(a, b) else {
        return (None, ProbeCache::default());
    };
    let Some(tri) = tri_of(r.pos, r.face) else {
        return (None, ProbeCache::default());
    };
    let c = contact(tri, r.point, r.t);
    let new = ProbeCache {
        node: s.meshes.k(r.x, r.z) as u32 + 1,
        face: r.face as u32,
        face_node: tri.face_node,
    };
    (Some(c), new)
}

/// `WheelContactFallback` (`0x442e23`): used when the wheel segment crosses no face. The game looks
/// for the tile in the track grid and uses its plane; here the nearest horizontal face whose plane
/// is under the point is used.
pub fn resource_contact(
    triangles: &[GroundTriangle],
    center: [f32; 3],
    max_height: f32,
    horizontal_radius: f32,
) -> Option<GroundContact> {
    let mut best: Option<(f32, GroundContact)> = None;
    for tri in triangles {
        let n = tri.plane.normal;
        if n[1].abs() < 0.7 || n[1].abs() < 1e-6 {
            continue;
        }
        // The plane height on the vertical of the centre: n·p + d = 0 ⇒ y.
        let y = -(n[0] * center[0] + n[2] * center[2] + tri.plane.d) / n[1];
        if (y - center[1]).abs() > max_height {
            continue;
        }
        let p = [center[0], y, center[2]];
        let contain = tri.contain(p);
        let c = tri.center();
        let dh = ((c[0] - center[0]).powi(2) + (c[2] - center[2]).powi(2)).sqrt();
        if !contain && dh > horizontal_radius {
            continue;
        }
        let score = if contain { 0.0 } else { dh };
        let best_now = match &best {
            None => true,
            Some((s, _)) => score < *s,
        };
        if best_now {
            best = Some((
                score,
                GroundContact {
                    point: p,
                    plane: tri.plane,
                    t: 0.0,
                    t_q12: 0,
                    from: tri.plane.distance(center),
                    db: 0.0,
                    face: tri.face,
                    material: tri.material,
                    material_code: tri.material_code,
                    normal_q12: [tri.plane_q12[0], tri.plane_q12[1], tri.plane_q12[2]],
                },
            ));
        }
    }
    best.map(|(_, c)| c)
}

/// Whether a face with this code answers the body with the flattened normal (`n_y >> 1`): the rule
/// of `FUN_00474f60` (`0x478219`–`0x4782dc`).
pub fn flattened_normal_in_contact(code: u8) -> bool {
    let c = i32::from(code as i8);
    (0..=lm24_data::car_contacts::MAX_MATERIAL).contains(&c)
        && lm24_data::car_contacts::flattened_normal(c, 1u32 << c)
}

/// Contact of the car body with a solid face (collision with a wall or object).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolidContact {
    /// The point where the segment crosses the plane (world).
    pub point: [f32; 3],
    /// The face normal in Q12 (`0x1000` = 1.0), turned to the side of point A (where the car comes
    /// from), as `FUN_0047bdc0` receives it.
    pub normal_q12: [i64; 3],
    /// The crossing parameter, `0..=1`, along `A→B`.
    pub t: f32,
    /// The face index and the material code.
    pub face: usize,
    pub material_code: u8,
    /// The index of the triangle in the tested list and the side (`+1`/`-1`) the car comes from, so
    /// the contact persists while the car is behind the plane.
    pub index: usize,
    pub side: f32,
    /// The local vertices of the triangle hit and the object position in `u` (copied from
    /// [`GroundTriangle::local`]).
    pub local: Option<TriangleLocation>,
}

/// Collision of the body with the solid faces: does the segment `a`→`b` (the car position in the
/// previous step and now, in world space) cross the plane of a solid face inside the triangle?
/// Returns the crossing closest to `a`.
pub fn solid_contact(
    triangles: &[GroundTriangle],
    a: [f32; 3],
    b: [f32; 3],
) -> Option<SolidContact> {
    let mut best: Option<SolidContact> = None;
    for (index, tri) in triangles.iter().enumerate() {
        let from = tri.plane.distance(a);
        let db = tri.plane.distance(b);
        // The segment must cross the plane (strictly opposite signs).
        if !((from > 0.0 && db < 0.0) || (from < 0.0 && db > 0.0)) {
            continue;
        }
        let t = from / (from - db);
        if !(0.0..=1.0).contains(&t) {
            continue;
        }
        if let Some(m) = &best {
            if m.t <= t {
                continue;
            }
        }
        let point = lerp(a, b, t);
        if !tri.contain(point) {
            continue;
        }
        let s = if from >= 0.0 { 1.0 } else { -1.0 };
        let n = tri.plane.normal;
        best = Some(SolidContact {
            point,
            normal_q12: [
                (n[0] * s * UNITS_PER_WORLD).round() as i64,
                (n[1] * s * UNITS_PER_WORLD).round() as i64,
                (n[2] * s * UNITS_PER_WORLD).round() as i64,
            ],
            t,
            face: tri.face,
            material_code: tri.material_code,
            index,
            side: s,
            local: tri.local,
        });
    }
    best
}

/// **The plan index of the solids** of [`new_contacts`] (speed only). Each triangle with `local`
/// and `pos_object_u` (and material ≠ 3) goes into the [`Self::SIDE_U`] cells its `x`/`z` box (in
/// the `.trk` `u` frame) touches. The cheap rejection of the search only keeps triangles whose box
/// touches `pos_body_u ± radius` on each axis; the cells of that square hold all of them, and the
/// search walks them in list order: the result is that of the whole list.
#[derive(Debug, Clone, Default)]
pub struct SolidIndex {
    /// How many triangles the indexed list had (so another list's index is not used).
    n: usize,
    cells: std::collections::HashMap<(i32, i32), Vec<u32>>,
}

impl SolidIndex {
    /// The side of a cell, in `u` (2 E).
    pub const SIDE_U: i64 = 8192;

    fn cell(v: i64) -> i32 {
        v.div_euclid(Self::SIDE_U) as i32
    }

    /// Indexes `ground`.
    pub fn new(ground: &[GroundTriangle]) -> Self {
        let mut cells: std::collections::HashMap<(i32, i32), Vec<u32>> = Default::default();
        for (i, t) in ground.iter().enumerate() {
            let Some(loc) = t.local else { continue };
            let Some(po) = loc.pos_object_u else { continue };
            if t.material_code == 3 {
                continue;
            }
            let axis = |k: usize| loc.vertices.map(|v| i64::from(v[k]) + i64::from(po[k]));
            let (xs, zs) = (axis(0), axis(2));
            let (x0, x1) = (xs.iter().copied().min().unwrap_or(0), xs.iter().copied().max().unwrap_or(0));
            let (z0, z1) = (zs.iter().copied().min().unwrap_or(0), zs.iter().copied().max().unwrap_or(0));
            for ix in Self::cell(x0)..=Self::cell(x1) {
                for iz in Self::cell(z0)..=Self::cell(z1) {
                    cells.entry((ix, iz)).or_default().push(i as u32);
                }
            }
        }
        SolidIndex { n: ground.len(), cells }
    }

    /// The triangles of the cells that the square `center ± radius` (in `x`/`z`) touches, in order.
    fn candidates(&self, center: [i32; 3], radius: i64) -> Vec<u32> {
        let (cx, cz) = (i64::from(center[0]), i64::from(center[2]));
        let mut v: Vec<u32> = Vec::new();
        for ix in Self::cell(cx - radius)..=Self::cell(cx + radius) {
            for iz in Self::cell(cz - radius)..=Self::cell(cz + radius) {
                if let Some(c) = self.cells.get(&(ix, iz)) {
                    v.extend_from_slice(c);
                }
            }
        }
        v.sort_unstable();
        v.dedup();
        v
    }
}

/// Input of [`new_contacts`]: everything in `u` (`pos >> 6`) and in the car frame, computed by the
/// caller.
#[derive(Debug, Clone, Copy)]
pub struct NewDetectionInput<'a> {
    /// Body position in `u` (`car.pos >> 6`).
    pub pos_body_u: [i32; 3],
    /// Car matrix (as in `car_sim`; world→local = `world_to_local`).
    pub orient: &'a [i16; 9],
    /// Step `delta` in the car frame (`[0x6c9904..0c]` = `(M·Δ)>>12`).
    pub delta_loc: [i32; 3],
    /// The swept box (`car_detection::swept_box`), in `u`, local to the car.
    pub limits: lm24_data::car_detection::Limits,
    /// Detection nodes of the same step (`[0x6c979c+4k]`, `k < [0x6c98bc]`), only used in the
    /// repetition inside the response (`persistent = true`). Not those of the previous step.
    pub previous: &'a [u32],
    /// `[0x6c98e0] != 0`: `false` in the detection, `true` only in the repetition inside the
    /// response.
    pub persistent: bool,
}

/// Result of [`new_contacts`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewContacts {
    /// The recorded list (`node` = triangle index in the flat list; `object` = 0).
    pub list: Vec<lm24_data::car_detection::LoggedContact>,
    /// The kind of each contact (`Face`/`Edge`/`Vertex`), in the same order.
    pub kinds: Vec<lm24_data::car_detection::Contact>,
    /// Triggers (material 4/7): `(kind, y)`.
    pub triggers: Vec<(u8, i32)>,
    /// How many were rejected by the persistent dedup or a full list.
    pub duplicated: usize,
    pub full: usize,
}

/// Contact detection (`FUN_00445360` + `FUN_00444050`) over the flat triangle list. Only tests
/// triangles with [`GroundTriangle::local`] and `pos_object_u`.
pub fn new_contacts(
    triangles: &[GroundTriangle],
    e: &NewDetectionInput<'_>,
) -> NewContacts {
    new_contacts_with_index(triangles, None, e)
}

/// [`new_contacts`] with the [`SolidIndex`] of `triangles` (speed only: the same result, without
/// walking the whole track). With the index of another list, it walks the whole list.
pub fn new_contacts_with_index(
    triangles: &[GroundTriangle],
    index: Option<&SolidIndex>,
    e: &NewDetectionInput<'_>,
) -> NewContacts {
    let mut out = NewContacts::default();
    let l = e.limits;
    // The 8 corners of the swept box (bit0→x, bit1→y, bit2→z; 0 = min, 1 = max).
    let corners: Vec<[i32; 3]> = (0..8usize)
        .map(|c| {
            [
                l[usize::from(c & 1 != 0)],
                l[2 + usize::from(c & 2 != 0)],
                l[4 + usize::from(c & 4 != 0)],
            ]
        })
        .collect();
    // A radius (norm 1) that covers the swept box in any orientation, plus a margin.
    let radius: i64 = (0..3)
        .map(|k| i64::from(l[2 * k]).abs().max(i64::from(l[2 * k + 1]).abs()))
        .sum::<i64>()
        + 0x100;
    // With the index, only the triangles near the body, in list order: the cheap rejection of
    // [`test_one_solid`] would drop all the others, so the result is the same.
    match index.filter(|i| i.n == triangles.len()) {
        Some(i) => {
            for k in i.candidates(e.pos_body_u, radius) {
                let k = k as usize;
                test_one_solid(k, &triangles[k], e, &corners, radius, &mut out);
            }
        }
        None => {
            for (k, tri) in triangles.iter().enumerate() {
                test_one_solid(k, tri, e, &corners, radius, &mut out);
            }
        }
    }
    out
}

/// One triangle of [`new_contacts`]: the cheap rejection, the cut, the crop and the record.
fn test_one_solid(
    index: usize,
    tri: &GroundTriangle,
    e: &NewDetectionInput<'_>,
    corners: &[[i32; 3]],
    radius: i64,
    out: &mut NewContacts,
) {
    use lm24_data::car_detection as d;
    use lm24_data::car_sim::world_to_local;
    let Some(loc) = tri.local else { return };
    let Some(po) = loc.pos_object_u else { return };
    // `0x44550a`: a node whose material byte +3 is 3 goes down without testing the polygon.
    if tri.material_code == 3 {
        return;
    }
    // Cheap rejection (speed only, same result): the list is the WHOLE track, so faces far from
    // the box are dropped here.
    {
        let mut outside = false;
        for k in 0..3 {
            let d = loc
                .vertices
                .map(|v| i64::from(v[k]) + i64::from(po[k]) - i64::from(e.pos_body_u[k]));
            if d.iter().all(|&x| x > radius) || d.iter().all(|&x| x < -radius) {
                outside = true;
                break;
            }
        }
        if outside {
            return;
        }
    }
    let verts: Vec<[i32; 3]> = loc
        .vertices
        .iter()
        .map(|v| {
            let w = [0, 1, 2].map(|k| i32::from(v[k]) + po[k] - e.pos_body_u[k]);
            world_to_local(e.orient, w)
        })
        .collect();
    let node_normal = [tri.plane_q12[0], tri.plane_q12[1], tri.plane_q12[2]];
    let nl = world_to_local(e.orient, node_normal.map(i32::from));
    // Cut (the role of the BSP): does the plane cross the swept box?
    let p0 = verts[0];
    let dist: [i32; 8] = std::array::from_fn(|i| {
        let c = corners[i];
        (0..3).fold(0i32, |s, k| {
            s.wrapping_add((c[k] - p0[k]).wrapping_mul(nl[k]))
        }) >> 12
    });
    let mask = d::corner_side(dist, d::SIDE_TABLE);
    if d::go_down_children(mask) != d::Descent::Sat {
        return;
    }
    let polygon = d::crop_polygon(&verts, e.limits);
    if polygon.len() < 3 {
        return;
    }
    let Some(c) =
        d::contact_in_polygon(&polygon, nl, e.delta_loc, node_normal, [0; 3], *e.orient, 1)
    else {
        return;
    };
    let (point, normal) = match c {
        d::Contact::Face { node_normal, point } => (point, node_normal.map(i32::from)),
        d::Contact::Edge { point, normal } => (point, normal),
        d::Contact::Vertex { normal, point } => (point, normal),
    };
    let new = d::LoggedContact {
        object: 0,
        node: index as u32,
        point,
        normal,
        flag: c.flag_face(),
    };
    let y_trigger = i32::from(loc.vertices[0][1]) + po[1];
    match d::log_contact(
        &mut out.list,
        e.previous,
        e.persistent,
        tri.material_code,
        y_trigger,
        new,
    ) {
        d::Record::Logged(_) => out.kinds.push(c),
        d::Record::Trigger { kind, y } => out.triggers.push((kind, y)),
        d::Record::Duplicated => out.duplicated += 1,
        d::Record::Full => out.full += 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground() -> GroundTriangle {
        let q12 = [0i16, 4096, 0, 0];
        GroundTriangle {
            vertices: [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
            indices: [0, 1, 2],
            plane: Plane::da_q12(q12),
            plane_q12: q12,
            material: 7,
            material_code: 5,
            local: None,
            flags: 0x00,
            face: 0,
            face_node: 0,
        }
    }

    #[test]
    fn q12_plane_divides_per_4096() {
        let p = Plane::da_q12([0, 4096, 0, -4096]);
        assert_eq!(p.normal, [0.0, 1.0, 0.0]);
        assert_eq!(p.d, -1.0);
        assert!(p.unit_normal());
        assert_eq!(p.distance([0.0, 3.0, 0.0]), 4.0);
    }

    #[test]
    fn displacement_carries_plane_to_world() {
        let p = Plane::da_q12([0, 4096, 0, 0]).shifted([0.0, 5.0, 0.0]);
        assert_eq!(p.d, 5.0);
        assert_eq!(p.distance([0.0, 5.0, 0.0]), 0.0);
        assert_eq!(p.normal, [0.0, 1.0, 0.0]);
    }

    #[test]
    fn one_segment_cross_contact_ground_in_middle() {
        let tri = ground();
        let a = [0.5, 1.0, 0.5];
        let b = [0.5, -1.0, 0.5];
        let c = wheel_contact(&[tri], a, b).expect("there should be contact");
        assert!((c.from - 1.0).abs() < 1e-6);
        assert!((c.db + 1.0).abs() < 1e-6);
        assert!((c.t - 0.5).abs() < 1e-6);
        assert_eq!(c.t_q12, 0x800);
        assert!((c.point[1]).abs() < 1e-6, "{:?}", c.point);
        assert!((c.point[0] - 0.5).abs() < 1e-6);
        assert!((c.point[2] - 0.5).abs() < 1e-6);
        assert_eq!(c.material, 7);
        assert_eq!(c.material_code, 5);
    }

    #[test]
    fn contact_brings_face_raw_normal() {
        let mut tri = ground();
        tri.plane_q12 = [123, 4000, -77, 0];
        let c = wheel_contact(&[tri], [0.5, 1.0, 0.5], [0.5, -1.0, 0.5])
            .expect("there should be contact");
        assert_eq!(c.normal_q12, [123, 4000, -77]);
        let nodes: [(u32, &[GroundTriangle]); 1] = [(LIST_NODE, &[tri])];
        let (c2, _) = wheel_contact_with_cache(
            &nodes,
            ProbeCache::default(),
            [0.5, 1.0, 0.5],
            [0.5, -1.0, 0.5],
        );
        assert_eq!(c2.map(|c| c.normal_q12), Some([123, 4000, -77]));
    }

    #[test]
    fn top_gate_cuts_wheel_in_air() {
        let tri = ground();
        assert!(wheel_contact(&[tri], [0.5, 4.0, 0.5], [0.5, -1.0, 0.5]).is_none());
        assert!(wheel_contact(&[tri], [0.5, 3.9, 0.5], [0.5, -1.0, 0.5]).is_some());
    }

    #[test]
    fn segment_all_plane_below_not_from_contact() {
        let tri = ground();
        assert!(wheel_contact(&[tri], [0.5, -4.0, 0.5], [0.5, -6.0, 0.5]).is_none());
        assert!(wheel_contact(&[tri], [0.5, -2.0, 0.5], [0.5, -3.5, 0.5]).is_none());
    }

    #[test]
    fn one_crossing_outside_triangle_not_from_contact() {
        let tri = ground();
        assert!(wheel_contact(&[tri], [5.0, 1.0, 0.5], [5.0, -1.0, 0.5]).is_none());
        assert!(tri.contain([2.0, 0.0, 0.0]));
        assert!(tri.contain([0.0, 0.0, 0.0]));
        assert!(!tri.contain([2.0, 0.0, 2.0]));
    }

    #[test]
    fn first_triangle_that_crosses_and_that_win() {
        let mut second = ground();
        second.face = 1;
        second.material = 99;
        second.vertices = [[0.0, 1.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 2.0]];
        second.plane = Plane::da_q12([0, 4096, 0, 4096]);
        second.plane_q12 = [0, 4096, 0, 4096];
        let c = wheel_contact(&[ground(), second], [0.5, 1.5, 0.5], [0.5, -1.5, 0.5])
            .expect("there should be contact");
        assert_eq!(c.face, 0, "the first in the list is the one that returns the contact");
        assert_eq!(c.material, 7);

        let c = wheel_contact(&[second, ground()], [0.5, 1.5, 0.5], [0.5, -1.5, 0.5])
            .expect("there should be contact");
        assert_eq!(c.face, 1);
        assert_eq!(c.material, 99);
    }

    #[test]
    fn one_parallel_segment_to_plane_not_from_contact() {
        let tri = ground();
        assert!(wheel_contact(&[tri], [0.5, 0.0, 0.5], [1.5, 0.0, 0.5]).is_none());
    }

    fn ground_in_face(face: usize) -> GroundTriangle {
        let mut t = ground();
        t.face = face;
        t
    }

    const SEG_A: [f32; 3] = [0.5, 1.0, 0.5];
    const SEG_B: [f32; 3] = [0.5, -1.0, 0.5];

    #[test]
    fn old_function_is_equal_new_without_face() {
        let list = [ground_in_face(3)];
        let (c, f) = wheel_contact_with_face(&list, SEG_A, SEG_B);
        assert_eq!(wheel_contact(&list, SEG_A, SEG_B), c);
        assert_eq!(f, Some((LIST_NODE, 3)));
        let (c, f) = wheel_contact_with_face(&list, [5.0, 1.0, 0.5], [5.0, -1.0, 0.5]);
        assert!(c.is_none() && f.is_none());
    }

    #[test]
    fn wheel_material_gate_and_0x18() {
        for c in 0u8..0x20 {
            assert_eq!(wheel_material_blocks(c), c == 3 || c == 4, "{c}");
        }
        assert!(!wheel_material_blocks(0x20));
        let mut f = ground_in_face(2);
        f.material_code = 3;
        let list = [ground_in_face(0), f];
        let nodes: [(u32, &[GroundTriangle]); 1] = [(7, &list)];
        let (c, _) =
            wheel_contact_with_cache(&nodes, ProbeCache { node: 7, face: 2, face_node: 0 }, SEG_A, SEG_B);
        assert_eq!(c.expect("contact").face, 0);
    }

    #[test]
    fn fetches_without_cache_has_no_material_gate() {
        let mut f = ground_in_face(2);
        f.material_code = 4;
        let list = [f];
        assert_eq!(wheel_contact(&list, SEG_A, SEG_B).expect("without the gate").face, 2);
        let nodes: [(u32, &[GroundTriangle]); 1] = [(7, &list)];
        let (c, _) =
            wheel_contact_with_cache(&nodes, ProbeCache { node: 7, face: 2, face_node: 0 }, SEG_A, SEG_B);
        assert_eq!(c.expect("the fallback finds it").face, 2);
    }

    #[test]
    fn empty_cache_falls_in_fetches() {
        let list = [ground_in_face(2)];
        let nodes: [(u32, &[GroundTriangle]); 1] = [(7, &list)];
        let (c, cache) = wheel_contact_with_cache(&nodes, ProbeCache::default(), SEG_A, SEG_B);
        assert!(c.is_some());
        assert_eq!(cache, ProbeCache { node: 7, face: 2, face_node: 0 });
    }

    #[test]
    fn cache_validates_hits_in_same_face() {
        let list = [ground_in_face(0), ground_in_face(2)];
        let nodes: [(u32, &[GroundTriangle]); 1] = [(7, &list)];
        let cache = ProbeCache { node: 7, face: 2, face_node: 0 };
        let (c, new) = wheel_contact_with_cache(&nodes, cache, SEG_A, SEG_B);
        assert_eq!(
            c.expect("contact").face,
            2,
            "the cached face, not the first in the list"
        );
        assert_eq!(new, cache);
    }

    #[test]
    fn stale_cache_falls_in_fetches_and_updates() {
        let list = [ground_in_face(0), ground_in_face(2)];
        let nodes: [(u32, &[GroundTriangle]); 1] = [(7, &list)];
        let (c, new) =
            wheel_contact_with_cache(&nodes, ProbeCache { node: 7, face: 9, face_node: 0 }, SEG_A, SEG_B);
        assert_eq!(c.expect("contact").face, 0);
        assert_eq!(new, ProbeCache { node: 7, face: 0, face_node: 0 });
        let mut far = ground_in_face(5);
        far.vertices = [[10.0, 0.0, 10.0], [12.0, 0.0, 10.0], [10.0, 0.0, 12.0]];
        let list2 = [far, ground_in_face(1)];
        let nos2: [(u32, &[GroundTriangle]); 1] = [(4, &list2)];
        let (c, new) =
            wheel_contact_with_cache(&nos2, ProbeCache { node: 4, face: 5, face_node: 0 }, SEG_A, SEG_B);
        assert_eq!(c.expect("contact").face, 1);
        assert_eq!(new, ProbeCache { node: 4, face: 1, face_node: 0 });
    }

    #[test]
    fn empty_list_does_not_enter_in_panic() {
        assert!(wheel_contact(&[], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]).is_none());
    }

    #[test]
    fn resource_finds_ground_in_gap() {
        let ground = vec![ground()];
        let c = resource_contact(&ground, [0.5, 0.02, 0.5], 0.06, 2.0).expect("the ground");
        assert!((c.point[1]).abs() < 1e-4, "point {:?}", c.point);
        let far = [3.0, 0.02, 3.0];
        assert!(
            resource_contact(&ground, far, 0.06, 2.0).is_none(),
            "outside the radius"
        );
        assert!(
            resource_contact(&ground, far, 0.06, 5.0).is_some(),
            "inside the radius"
        );
        assert!(resource_contact(&ground, [0.5, 0.5, 0.5], 0.06, 2.0).is_none());
    }

    #[test]
    fn one_degenerate_triangle_does_not_contain_nor_from_contact() {
        let q12 = [0i16, 4096, 0, -4096 * 3];
        let ghost = GroundTriangle {
            vertices: [[7.0, -3.0, 3.0], [7.0, -3.5, 3.0], [7.0, -2.5, 3.0]],
            indices: [0, 1, 2],
            plane: Plane::da_q12(q12),
            plane_q12: q12,
            material: 0,
            material_code: 0,
            local: None,
            flags: 0,
            face: 0,
            face_node: 0,
        };
        assert!(!ghost.contain([0.0, 3.0, 0.0]));
        assert!(!ghost.contain([7.0, -3.0, 3.0]));
        assert!(wheel_contact(&[ghost], [0.0, 0.0, 0.0], [0.0, -5.0, 0.0]).is_none());
        assert!(resource_contact(&[ghost], [0.0, 3.0, 0.0], 0.06, 2.0).is_none());
    }

    fn wall(code: u8) -> Vec<GroundTriangle> {
        let q12 = [0i16, 0, -4096, -4096];
        let t = |v: [[f32; 3]; 3]| GroundTriangle {
            vertices: v,
            indices: [0, 1, 2],
            plane: Plane::da_q12(q12),
            plane_q12: q12,
            material: 0,
            material_code: code,
            local: None,
            flags: 0,
            face: 0,
            face_node: 0,
        };
        vec![
            t([[0.0, 0.0, 1.0], [4.0, 0.0, 1.0], [0.0, 4.0, 1.0]]),
            t([[4.0, 0.0, 1.0], [4.0, 4.0, 1.0], [0.0, 4.0, 1.0]]),
        ]
    }

    #[test]
    fn only_mask_0x642_codes_flatten_normal() {
        for c in [1u8, 6, 9, 10] {
            assert!(flattened_normal_in_contact(c), "code {c}");
        }
        for c in [0u8, 2, 3, 5, 7, 8, 11, 31, 0x20, 0xff] {
            assert!(!flattened_normal_in_contact(c), "code {c}");
        }
    }

    #[test]
    fn segment_that_crosses_one_contact_solid_wall_with_a_side_normal() {
        let w = wall(2);
        let c = solid_contact(&w, [1.0, 1.0, 0.5], [1.0, 1.0, 1.5]).expect("wall");
        assert!((c.point[2] - 1.0).abs() < 1e-4, "{:?}", c.point);
        assert_eq!(c.normal_q12, [0, 0, -4096]);
        let c = solid_contact(&w, [1.0, 1.0, 1.5], [1.0, 1.0, 0.5]).expect("wall");
        assert_eq!(c.normal_q12, [0, 0, 4096]);
    }

    #[test]
    fn contact_carries_local_vertices_and_object_position() {
        let mut w = wall(2);
        let l = TriangleLocation {
            vertices: [[0, 0, 4096], [16384, 0, 4096], [0, 16384, 4096]],
            pos_object_u: Some([-148_824, 0, -282_848]),
        };
        w[0].local = Some(l);
        let c = solid_contact(&w, [1.0, 1.0, 0.5], [1.0, 1.0, 1.5]).expect("wall");
        assert_eq!(c.local, Some(l));

        let without = solid_contact(&wall(2), [1.0, 1.0, 0.5], [1.0, 1.0, 1.5]).unwrap();
        assert_eq!(without.local, None);
    }

    #[test]
    fn outside_triangle_or_without_cross_not_from_contact_and_code_9_gives() {
        assert!(solid_contact(&wall(9), [1.0, 1.0, 0.5], [1.0, 1.0, 1.5]).is_some());
        let w = wall(2);
        assert!(solid_contact(&w, [9.0, 1.0, 0.5], [9.0, 1.0, 1.5]).is_none());
        assert!(solid_contact(&w, [1.0, 1.0, 0.2], [1.0, 1.0, 0.8]).is_none());
        assert!(solid_contact(&w, [1.0, 1.0, 1.5], [1.0, 1.0, 2.5]).is_none());
    }
}
