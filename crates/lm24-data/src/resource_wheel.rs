//! The fallback of the wheel contact: `WheelContactFallback` (`0x442c30`) and its walk of the face
//! BSP, `FUN_00445c20`.
//!
//! When the stored face of the wheel no longer holds, the game searches again: it looks at the grid
//! cells touched by the box of the wheel's segment and, in each cell whose mesh touches that box,
//! goes down the face tree. Each face the segment crosses replaces the previous one: the last one
//! found is kept.

use crate::trk::{CellMesh, TrkFile};

/// The division adjustment of `FUN_00445c20`: `IDIV`, and then the remainder `SAR 31` added to the
/// quotient (−1 when the remainder is negative).
#[must_use]
pub fn div_with_adjustment(n: i32, d: i32) -> i32 {
    if d == 0 {
        return 0;
    }
    n.wrapping_div(d).wrapping_add(n.wrapping_rem(d) >> 31)
}

/// A hit: the face of the mesh and the point, local to the mesh (before adding the cell position).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitInMesh {
    pub face: usize,
    pub point: [i32; 3],
    /// The `t` of the crossing in Q12.
    pub t: i32,
}

const EMPTY: u16 = 0x3ff;

fn children(v: i32) -> [u16; 3] {
    // `AND 0x3ff`, `SAR 0xa; AND 0x3ff`, `SAR 0x14; AND 0x3ff` (`0x445ccc..0x445ce6`).
    [
        (v & 0x3ff) as u16,
        ((v >> 10) & 0x3ff) as u16,
        ((v >> 20) & 0x3ff) as u16,
    ]
}

fn distance(p: [i32; 3], n: [i32; 3], d: i32) -> i32 {
    let s = p[0]
        .wrapping_mul(n[0])
        .wrapping_add(p[1].wrapping_mul(n[1]))
        .wrapping_add(p[2].wrapping_mul(n[2]));
    (s >> 12).wrapping_sub(d)
}

/// The `x`/`z` of the vertex of face vertex `k` (`MOVSX` of the `short` `+0` and `+4` of the
/// vertex).
fn xz(m: &CellMesh, k: usize) -> Option<(i32, i32)> {
    let v = m.vertices.get(m.face_vertices.get(k)?.position)?;
    Some((v[0], v[2]))
}

/// The edge test (`0x445dae..0x445ef8`; the same in `WheelGroundContact`) of the point `(x, z)`
/// against face `i`.
pub fn inside(m: &CellMesh, i: usize, x: i32, z: i32) -> bool {
    let Some(f) = m.faces.get(i) else { return false };
    let start = f.first;
    let end = m.faces.get(i + 1).map_or(m.face_vertices.len(), |g| g.first);
    if end <= start {
        return false;
    }
    let Some((mut xa, mut za)) = xz(m, end - 1) else { return false };
    let (mut right, mut left) = (false, false); // `[ESP+0x40]`, `[ESP+0x3c]`
    for k in start..end {
        let Some((xc, zc)) = xz(m, k) else { return false };
        if (za <= z && z < zc) || (z < za && zc <= z) {
            if xa <= x && xc <= x {
                right = true;
            } else if xa > x && xc > x {
                left = true;
            } else {
                let xi = if zc > za {
                    div_with_adjustment((z - za).wrapping_mul(xc - xa), zc - za).wrapping_add(xa)
                } else {
                    div_with_adjustment((z - zc).wrapping_mul(xa - xc), za - zc).wrapping_add(xc)
                };
                if x < xi {
                    left = true;
                } else {
                    right = true;
                }
            }
        }
        xa = xc;
        za = zc;
    }
    right && left
}

/// `FUN_00445c20(node, _, a, b, mesh)`: the walk from node `node`, with `a`/`b` local to the mesh.
/// Each hit replaces `hit`.
pub fn wheel_crossing(
    m: &CellMesh,
    node: u16,
    a: [i32; 3],
    b: [i32; 3],
    hit: &mut Option<HitInMesh>,
) {
    visit(m, node, a, b, hit, 0);
}

fn visit(
    m: &CellMesh,
    node: u16,
    a: [i32; 3],
    b: [i32; 3],
    hit: &mut Option<HitInMesh>,
    prof: usize,
) {
    if node == EMPTY || prof > m.faces.len() {
        return;
    }
    let i = usize::from(node);
    let Some(f) = m.faces.get(i) else { return };
    let n = [i32::from(f.plane[0]), i32::from(f.plane[1]), i32::from(f.plane[2])];
    let d = i32::from(f.plane[3]);
    let from = distance(a, n, d);
    let db = distance(b, n, d);
    let [c0, c1, c2] = children(f.extra[2]);
    let go_down = |c: u16, hit: &mut Option<HitInMesh>| {
        visit(m, c, a, b, hit, prof + 1);
    };
    if from <= -4 && db <= -4 {
        // `0x4460e8`
        go_down(c0, hit);
        go_down(c1, hit);
    } else if from >= 4 && db >= 4 {
        // `0x4460a2`
        go_down(c0, hit);
        go_down(c2, hit);
    } else if from >= 4 {
        // `0x446022`
        go_down(c2, hit);
        go_down(c1, hit);
        go_down(c0, hit);
    } else {
        // `0x445d27`: `t` and the point.
        let den = from.wrapping_sub(db);
        let t = if den == 0 {
            0
        } else if den > 0 {
            div_with_adjustment(from.wrapping_shl(12), den)
        } else {
            div_with_adjustment(from.wrapping_shl(12), db.wrapping_sub(from)).wrapping_neg()
        };
        let p = [0, 1, 2].map(|k| a[k].wrapping_add(b[k].wrapping_sub(a[k]).wrapping_mul(t) >> 12));
        if inside(m, i, p[0], p[2]) {
            *hit = Some(HitInMesh { face: i, point: p, t });
        }
        go_down(c2, hit);
        go_down(c1, hit);
        go_down(c0, hit);
    }
}

/// The distance of `WheelGroundContact` (`0x44233b..0x442451`): each coordinate goes through `FILD;
/// FMUL 2⁻¹²; FSTP float`.
fn cache_distance(p: [i32; 3], n: [i32; 3], d: i32) -> i32 {
    let s: i64 = (0..3).map(|k| i64::from(p[k]) * i64::from(n[k])).sum();
    let v = (s >> 12).clamp(-0x8000, 0x7fff) as i32;
    v - d
}

/// `WheelGroundContact` (`0x442250`): only the face `face` of the cached tile (`pos` =
/// `tile+0x20..0x28`), with `a`/`b` in the world (`u`).
pub fn cache_face(
    m: &CellMesh,
    face: usize,
    pos: [i32; 3],
    block: bool,
    a: [i32; 3],
    b: [i32; 3],
) -> Option<HitInMesh> {
    let f = m.faces.get(face)?;
    let n = [i32::from(f.plane[0]), i32::from(f.plane[1]), i32::from(f.plane[2])];
    let d = i32::from(f.plane[3]);
    let la = [0, 1, 2].map(|k| a[k].wrapping_sub(pos[k]));
    let lb = [0, 1, 2].map(|k| b[k].wrapping_sub(pos[k]));
    let from = cache_distance(la, n, d);
    let db = cache_distance(lb, n, d);
    if (from <= -4 && db <= -4) || (from >= 4 && db >= 4) || from >= 4 || block {
        return None;
    }
    let den = from - db;
    let t = if den == 0 {
        0
    } else if den > 0 {
        div_with_adjustment(from.wrapping_shl(12), den)
    } else {
        div_with_adjustment(from.wrapping_shl(12), db - from).wrapping_neg()
    };
    let p = [0, 1, 2].map(|k| la[k].wrapping_add(lb[k].wrapping_sub(la[k]).wrapping_mul(t) >> 12));
    if !inside(m, face, p[0], p[2]) {
        return None;
    }
    Some(HitInMesh {
        face,
        point: [0, 1, 2].map(|k| p[k].wrapping_add(pos[k])),
        t,
    })
}

/// `BodyGroundContact` (`0x442720`, the body probe of `CarBuildPose*`): [`cache_face`] with a guard
/// before it on each axis of the two points.
pub fn body_cache_face(
    m: &CellMesh,
    face: usize,
    pos: [i32; 3],
    block: bool,
    a: [i32; 3],
    b: [i32; 3],
) -> Option<HitInMesh> {
    let near = |p: [i32; 3]| (0..3).all(|k| p[k].wrapping_sub(pos[k]).wrapping_abs() < 0x7ff9);
    if !near(a) || !near(b) {
        return None;
    }
    cache_face(m, face, pos, block, a, b)
}

/// A grid cell for the fallback: the mesh (`cell+8`) and the position (`cell+0x20..0x28`).
#[derive(Debug, Clone, Copy)]
pub struct ResourceCell<'a> {
    pub mesh: &'a CellMesh,
    pub pos: [i32; 3],
}

/// The cell grid (`DAT_006f5810`): bases `DAT_006fb72c`/`DAT_006fb730` and limits `DAT_006fb728`
/// (in `x`, the row) and `DAT_006fb720` (in `z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceGrid {
    pub base_x: i32,
    pub base_z: i32,
    pub n_x: i32,
    pub n_z: i32,
}

/// The result of the fallback: the cell `(x, z)`, the face and the point in the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceContact {
    pub x: i32,
    pub z: i32,
    pub face: usize,
    pub point: [i32; 3],
    /// The position of the cell found (`cell+0x20..0x28`).
    pub pos: [i32; 3],
    /// The `t` of the crossing in Q12.
    pub t: i32,
}

/// `WheelContactFallback` (`0x442c30`) with `a`/`b` already in the world (`u`). The cells come from
/// `cell(x, z)` (`None` = null pointer in the grid).
pub fn wheel_resource<'a>(
    a: [i32; 3],
    b: [i32; 3],
    g: ResourceGrid,
    cell: impl Fn(i32, i32) -> Option<ResourceCell<'a>>,
) -> Option<ResourceContact> {
    let max = [0, 1, 2].map(|k| a[k].max(b[k]));
    let min = [0, 1, 2].map(|k| a[k].min(b[k]));
    let z1 = (max[2].wrapping_sub(g.base_z).wrapping_add(0x4000)) >> 13;
    let z0 = (min[2].wrapping_sub(g.base_z).wrapping_sub(0x4000)) >> 13;
    let x1 = (max[0].wrapping_add(0x4000).wrapping_sub(g.base_x)) >> 13;
    let x0 = (min[0].wrapping_sub(0x4000).wrapping_sub(g.base_x)) >> 13;
    let mut found: Option<ResourceContact> = None;
    for z in z0..=z1 {
        for x in x0..=x1 {
            if !(0..g.n_x).contains(&x) || !(0..g.n_z).contains(&z) {
                continue;
            }
            let Some(c) = cell(x, z) else { continue };
            let bx = c.mesh.bounds.map(i32::from);
            let p = c.pos;
            let play = bx[0] + p[0] <= max[0]
                && min[0] <= bx[1] + p[0]
                && bx[2] + p[1] <= max[1]
                && min[1] <= bx[3] + p[1]
                && bx[4] + p[2] <= max[2]
                && min[2] <= bx[5] + p[2];
            if !play {
                continue;
            }
            let Some(root) = c.mesh.bsp_root.and_then(|r| u16::try_from(r).ok()) else {
                continue;
            };
            let la = [0, 1, 2].map(|k| a[k].wrapping_sub(p[k]));
            let lb = [0, 1, 2].map(|k| b[k].wrapping_sub(p[k]));
            let mut hit = None;
            wheel_crossing(c.mesh, root, la, lb, &mut hit);
            if let Some(h) = hit {
                found = Some(ResourceContact {
                    x,
                    z,
                    face: h.face,
                    point: [0, 1, 2].map(|k| h.point[k].wrapping_add(p[k])),
                    pos: p,
                    t: h.t,
                });
            }
        }
    }
    found
}

/// The grid of meshes of a track for the fallback: the meshes and positions of the cells
/// (`DAT_006f5810`), the dimensions and the base.
#[derive(Debug, Clone)]
pub struct GridMeshes {
    pub grid: ResourceGrid,
    /// By `k = x · n_z + z`: the mesh and the position of the cell.
    cells: Vec<Option<(CellMesh, [i32; 3])>>,
}

impl GridMeshes {
    /// From the `.trk`. The dimensions are `(DAT_006fb728, DAT_006fb720)` of the file; the base is
    /// that of `ReadTrackMeshRecords` `0x456b4e`.
    pub fn from_trk(t: &TrkFile) -> Option<Self> {
        let (n, m) = t.dims;
        let mut cells: Vec<Option<(CellMesh, [i32; 3])>> = vec![None; (n * m) as usize];
        let mut base = None;
        for rec in t.cell_records() {
            let (Some(mesh), Some(pos)) = (rec.mesh(t.bytes()), t.cell_position_in_game(&rec))
            else {
                continue;
            };
            let (x, z) = (rec.row as i32, rec.col as i32);
            base = Some([pos[0] - 0x1000 - (x << 13), pos[2] - 0x1000 - (z << 13)]);
            let k = (rec.row * m + rec.col) as usize;
            if let Some(s) = cells.get_mut(k) {
                *s = Some((mesh, pos));
            }
        }
        let [base_x, base_z] = base?;
        Some(Self {
            grid: ResourceGrid {
                base_x,
                base_z,
                n_x: n as i32,
                n_z: m as i32,
            },
            cells,
        })
    }

    /// Cell `k` (`x · n_z + z`).
    pub fn cell_k(&self, k: usize) -> Option<ResourceCell<'_>> {
        self.cells
            .get(k)?
            .as_ref()
            .map(|(mesh, pos)| ResourceCell { mesh, pos: *pos })
    }

    /// The index `k` of cell `(x, z)`.
    pub fn k(&self, x: i32, z: i32) -> usize {
        (x * self.grid.n_z + z) as usize
    }

    /// [`wheel_resource`] on this grid.
    pub fn resource(&self, a: [i32; 3], b: [i32; 3]) -> Option<ResourceContact> {
        wheel_resource(a, b, self.grid, |x, z| self.cell_k(self.k(x, z)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trk::{MeshFace, MeshFaceVertex};

    fn fv(position: usize) -> MeshFaceVertex {
        MeshFaceVertex {
            position,
            color_index: 0,
            uv: [0.0; 4],
        }
    }

    fn mesh() -> CellMesh {
        let q = |y: i32| [[-100, y, -100], [100, y, -100], [100, y, 100], [-100, y, 100]];
        let mut vertices = q(0).to_vec();
        vertices.extend(q(-2));
        CellMesh {
            record_offset: 0,
            start: 0,
            unknown0: 0,
            vertex_count: 8,
            vertices,
            bounds: [-100, 100, -2, 0, -100, 100],
            faces: vec![
                MeshFace {
                    first: 0,
                    plane: [0, 0x1000, 0, 0],
                    extra: [0, 0, (0x3ff | (0x3ff << 10) | (1 << 20)) as i32, 0],
                },
                MeshFace {
                    first: 4,
                    plane: [0, 0x1000, 0, -2],
                    extra: [0, 0, (0x3ff | (0x3ff << 10) | (0x3ff << 20)) as i32, 0],
                },
            ],
            face_vertices: (0..8).map(fv).collect(),
            face_list_gap: 0,
            objects: Vec::new(),
            field_before_face_vertices: None,
            bsp_root: Some(0),
        }
    }

    #[test]
    fn cache_face_hits_and_has_gates() {
        let m = mesh();
        let pos = [0x2000, 0, 0x2000];
        let w = |x: i32, y: i32, z: i32| [0x2000 + x, y, 0x2000 + z];
        let h = cache_face(&m, 0, pos, false, w(10, 1, 20), w(10, -10, 20)).expect("hit");
        assert_eq!(h.point, w(10, 0, 20));
        assert!(cache_face(&m, 0, pos, true, w(10, 1, 20), w(10, -10, 20)).is_none());
        assert!(cache_face(&m, 0, pos, false, w(10, 40, 20), w(10, 1, 20)).is_none());
        assert!(cache_face(&m, 0, pos, false, w(150, 1, 20), w(150, -10, 20)).is_none());
        assert!(cache_face(&m, 0, pos, false, w(10, -5, 20), w(10, -10, 20)).is_none());
    }

    #[test]
    fn body_probe_has_0x7ff9_guard() {
        let m = mesh();
        let pos = [0x2000, 0, 0x2000];
        let w = |x: i32, y: i32, z: i32| [0x2000 + x, y, 0x2000 + z];
        assert!(body_cache_face(&m, 0, pos, false, w(10, 1, 20), w(10, -10, 20)).is_some());
        assert!(body_cache_face(&m, 0, pos, false, w(10, 1, 20), w(10, -0x7ff9, 20)).is_none());
        assert!(body_cache_face(&m, 0, pos, false, w(10, 1, 20), w(10, -0x7ff8, 20)).is_some());
    }

    #[test]
    fn division_takes_1_with_negative_rest() {
        assert_eq!(div_with_adjustment(7, 2), 3);
        assert_eq!(div_with_adjustment(-7, 2), -4);
        assert_eq!(div_with_adjustment(-8, 2), -4);
        assert_eq!(div_with_adjustment(7, -2), -3);
    }

    #[test]
    fn win_crossing_last_hit() {
        let m = mesh();
        let mut h = None;
        wheel_crossing(&m, 0, [10, 1, 20], [10, -10, 20], &mut h);
        let h = h.expect("hit");
        assert_eq!(h.face, 1, "face 1 is visited after face 0 (child c2)");
        assert_eq!(h.point[1], -2);
    }

    #[test]
    fn outside_square_does_not_hit() {
        let m = mesh();
        let mut h = None;
        wheel_crossing(&m, 0, [150, 1, 20], [150, -10, 20], &mut h);
        assert!(h.is_none());
    }

    #[test]
    fn above_window_does_not_test_face() {
        let m = mesh();
        let mut h = None;
        wheel_crossing(&m, 0, [10, 40, 20], [10, 1, 20], &mut h);
        assert!(h.is_none());
    }

    #[test]
    fn cell_resource_sum_position() {
        let m = mesh();
        let g = ResourceGrid { base_x: 0, base_z: 0, n_x: 4, n_z: 4 };
        let pos = [0x2000, 0, 0x2000];
        let c = wheel_resource(
            [0x2000 + 10, 1, 0x2000 + 20],
            [0x2000 + 10, -10, 0x2000 + 20],
            g,
            |x, z| (x == 1 && z == 1).then_some(ResourceCell { mesh: &m, pos }),
        )
        .expect("contact");
        assert_eq!((c.x, c.z, c.face), (1, 1, 1));
        assert_eq!(c.point, [0x2000 + 10, -2, 0x2000 + 20]);
    }
}
