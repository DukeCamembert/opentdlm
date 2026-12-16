//! The game track: nodes (`DAT_006c1ab4`) and regions (`DAT_006fb784`) for the engine.
//!
//! The source is the `.trk`: [`lm24_data::trk_nodes::Table`] reads the chained table of
//! `FUN_004248d0` (33 regions; 341 nodes of 132 B on `track02`). This module converts units and
//! frames, and translates to the [`crate::ai::Node`] used by the AI and by `CarTrackProgress`.
//!
//! Units: node centres and region boxes are in `u`; the engine works in `raw` (`CarState::pos`,
//! `raw = u × 64`) and in `E` (`u ÷ 4096`). The game frame and the world are related by a
//! translation only.

use std::collections::HashMap;

use lm24_data::trk_nodes::Table;

use crate::ai::{self, No, NODE_LINES};
use crate::world::Track;

/// `raw` (the unit of `CarState::pos`) per game `u`: `64` (`car_sim::POS_SHIFT` = 6).
pub const RAW_PER_U: i64 = 64;
/// `u` per world unit (`E`): `4096`.
pub const U_PER_E: f32 = 4096.0;
/// The region checked by `CarCrossGate` (`FUN_0047c210(0x10, …)`).
pub const GATE_REGION: usize = 16;
/// Cell side of the spatial index of fit targets (in `E`).
const CELL_SIDE: f32 = 4.0;

/// Transform from the game frame to the world: a translation `(tx, tz)` on the plane and one on
/// `y`. There is no rotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Alignment {
    /// The `(x, z)` translation, in `E`.
    pub translation: [f32; 2],
    /// The `y` translation, in `E`.
    pub height: f32,
    /// Fit quality: RMS and maximum distance to the road, in `E`.
    pub rms: f32,
    pub maximum: f32,
}

impl Alignment {
    /// Game (in `E`) to world (in `E`).
    #[inline]
    pub fn to_world(&self, p: [f32; 3]) -> [f32; 3] {
        [
            p[0] + self.translation[0],
            p[1] + self.height,
            p[2] + self.translation[1],
        ]
    }

    /// World (in `E`) to game (in `E`).
    #[inline]
    pub fn to_game(&self, p: [f32; 3]) -> [f32; 3] {
        [
            p[0] - self.translation[0],
            p[1] - self.height,
            p[2] - self.translation[1],
        ]
    }
}

/// The track as nodes: what the engine uses from the `.trk` table.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeTrack {
    /// The nodes in the game's order (the index is the `CarTrackProgress` node).
    pub nodes: Vec<No>,
    /// The boxes of each region, in `u`.
    pub regions: Vec<Vec<lm24_data::trk_nodes::Box>>,
    /// Game frame → world alignment.
    pub alignment: Alignment,
    /// Raw centres (in `u`), compared by `CarTrackProgress`.
    pub centers_u: Vec<[i32; 3]>,
    /// The pit box table (`0x4bc82c + i·4`, `+0`: the node of each box; `0x4bd964` = the count), in
    /// `FUN_004248d0` order ([`lm24_data::trk_nodes::Table::pits`]).
    pub pits: Vec<usize>,
    /// The nodes as `CarTrackProgress` (`0x47ce60`) reads them for `+0x2550`: ways `+0x24`/`+0x2a`
    /// and base `+0x52` ([`Table::in_from_lap`]).
    pub in_from_lap: Vec<lm24_data::car_race::LapNode>,
    /// `DAT_006c1aa8` (lap length in the units of `+0x264c`, [`Table::length_1aa8`]).
    pub length_1aa8: i32,
    /// `node+0x4e` (first `i32` of the `.trk` tail): node heading, 4096 = one turn.
    pub headings_4e: Vec<i16>,
    /// `node+0x44`: length of the edge from the previous node, in `u`.
    pub lengths_44: Vec<i32>,
    /// Regions of the grid cells (`cell+0x40`), used by `PrepareObjectModel` to cull objects; empty
    /// until [`CellRegions::from_track`] fills it.
    pub cell_regions: CellRegions,
}

/// The cell grid with its regions (`0x6f5810`, `cell+0x40`), read by `PrepareObjectModel`
/// (`0x45d620`, `0x45d84a..0x45d93e`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CellRegions {
    /// `DAT_006fb728`: rows (`x`).
    pub width: i32,
    /// `DAT_006fb720`: columns (`z`).
    pub height: i32,
    /// `DAT_006fb72c/730`: corner of cell `(0, 0)`, in `u` (the centre minus `0x1000`).
    pub origin: [i32; 2],
    /// `x * height + z`: `Some(+0x40)` for cells with a mesh, `None` for empty ones (null pointer).
    pub cells: Vec<Option<u32>>,
}

impl CellRegions {
    /// The track grid: the corner as in `ReadTrackMeshRecords` (`0x456b9a..0x456bc2`) and the
    /// `.trk` regions.
    pub fn from_track(p: &Track) -> Self {
        let (n, m) = (p.dims.0 as i32, p.dims.1 as i32);
        let mut cells = vec![None; (n.max(0) * m.max(0)) as usize];
        for c in &p.cells {
            let (x, z) = (c.line as i32, c.column as i32);
            if x < n && z < m && !c.faces.is_empty() {
                cells[(x * m + z) as usize] = Some(c.regions);
            }
        }
        CellRegions {
            width: n,
            height: m,
            origin: [
                (p.displacement_x * crate::ground::UNITS_PER_WORLD) as i32 - 0x1000,
                (p.displacement_z * crate::ground::UNITS_PER_WORLD) as i32 - 0x1000,
            ],
            cells,
        }
    }

    fn at(&self, x: i32, z: i32) -> Option<u32> {
        self.cells.get((x * self.height + z) as usize).copied().flatten()
    }

    /// Regions of the cell of an object at `(x, z)` (`u`): cell `(x>>13, z>>13)` and, if empty, the
    /// row above, the row below, the previous column and the next one, with the original's guards
    /// (`0x45d84a..`).
    pub fn from_object(&self, x: i32, z: i32) -> Option<u32> {
        let (n, m) = (self.width, self.height);
        let gx = (x - self.origin[0]) >> 13;
        let gz = (z - self.origin[1]) >> 13;
        let mut c = if gx >= 0 && gz >= 0 && gx < n && gz < m { self.at(gx, gz) } else { None };
        if c.is_none() && gx > 0 && gz >= 0 && gx - 1 < n && gz < m {
            c = self.at(gx - 1, gz);
        }
        if c.is_none() && gx > -2 && gz >= 0 && gx + 1 < n && gz < m {
            c = self.at(gx + 1, gz);
        }
        if c.is_none() && gx >= 0 && gz > 0 && gx < n && gz - 1 < m {
            c = self.at(gx, gz - 1);
        }
        if c.is_none() && gx >= 0 && gz > -2 && gx < n && gz + 1 < m {
            c = self.at(gx, gz + 1);
        }
        c
    }
}

impl NodeTrack {
    /// Builds the track from the table and an alignment (see [`align_road`]).
    ///
    /// The node centre is the mean of its first 2 points (`FUN_004248d0`). The 4 lines are points
    /// 4..7.
    pub fn from_table(t: &Table, alignment: Alignment) -> Self {
        let n = t.nodes.len();
        let centers_u: Vec<[i32; 3]> = t.nodes.iter().map(|node| node.center()).collect();
        // The 8 points of each node, in world space. The 4 lines are the last 4 (`+0x24..+0x36` of
        // the runtime node), stored as `point − center`.
        let in_world = |c: [i32; 3]| -> [f32; 3] {
            alignment.to_world([
                c[0] as f32 / U_PER_E,
                c[1] as f32 / U_PER_E,
                c[2] as f32 / U_PER_E,
            ])
        };
        let centers: Vec<[f32; 3]> = centers_u.iter().map(|c| in_world(*c)).collect();
        let points: Vec<Vec<[f32; 3]>> = t
            .nodes
            .iter()
            .map(|node| node.points.iter().map(|p| in_world(*p)).collect())
            .collect();
        let scale = RAW_PER_U as f32 * U_PER_E;
        let mut nodes = Vec::with_capacity(n);
        // Runtime `node+0x4c` (the file byte + `0x10` near the pit lane).
        let flags = t.runtime_flags();
        for (i, node) in t.nodes.iter().enumerate() {
            let c = centers[i];
            let center = [
                (c[0] * scale).round() as i32,
                (c[1] * scale).round() as i32,
                (c[2] * scale).round() as i32,
            ];
            // The 4 lines: points 4..7 of the node, each with its angle from the file
            // (`FUN_004248d0` `0x425580..0x4255fe`: `i32` 3..6 of the tail).
            let mut lines = [center; NODE_LINES];
            let mut angles = [0i16; NODE_LINES];
            for k in 0..NODE_LINES {
                let p = points[i][4 + k];
                lines[k] = [
                    (p[0] * scale).round() as i32,
                    (p[1] * scale).round() as i32,
                    (p[2] * scale).round() as i32,
                ];
                angles[k] = node.tail_i32[2 + k] as i16;
            }
            // The edges: points 0 and 1 of the node (`+0x0c`/`+0x18` of the runtime node), used by
            // the gates (`FUN_00416240`) as the track edges.
            let edge = |p: [f32; 3]| {
                [
                    (p[0] * scale).round() as i32,
                    (p[1] * scale).round() as i32,
                    (p[2] * scale).round() as i32,
                ]
            };
            nodes.push(No {
                center,
                edges: [edge(points[i][0]), edge(points[i][1])],
                odd_edges: [edge(points[i][2]), edge(points[i][3])],
                lines,
                angles,
                flags: flags[i],
                pit_lane: u8::from(node.from_pits_lane()),
                tolerance: 0,
                speed: node.speed(),
                lateral: [0; NODE_LINES],
            });
        }
        // `+0x50` (derived by `FUN_004248d0`): the angle of line 0 of node `i + 2` minus that of
        // node `i − 2`, wrapped to `±0x800`. `AiSenseTrack` adds its magnitude to `0x155` in the
        // limit.
        let m = nodes.len();
        if m > 0 {
            let tol: Vec<u16> = (0..m)
                .map(|i| {
                    let a = nodes[(i + 2) % m].angles[0];
                    let b = nodes[(i + 2 * m - 2) % m].angles[0];
                    let mut d = a.wrapping_sub(b);
                    if d > 0x800 {
                        d = d.wrapping_sub(0x1000);
                    } else if d < -0x800 {
                        d = d.wrapping_add(0x1000);
                    }
                    d as u16
                })
                .collect();
            for (node, t) in nodes.iter_mut().zip(tol) {
                node.tolerance = t;
            }
        }
        // `node+0x54..0x5a` (`FUN_004243f0`, after `FUN_004248d0`).
        crate::traffic::lateral_4243f0(&mut nodes);
        NodeTrack {
            nodes,
            regions: t.regions.iter().map(|r| r.boxes.clone()).collect(),
            alignment,
            centers_u,
            pits: t.pits(),
            in_from_lap: t.in_from_lap(),
            length_1aa8: t.length_1aa8(),
            headings_4e: t.nodes.iter().map(|node| node.tail_i32[0] as i16).collect(),
            lengths_44: t.nodes.iter().map(|node| node.length_44()).collect(),
            cell_regions: CellRegions::default(),
        }
    }

    /// Number of nodes (`+0x540` in `CarTrackProgress` wraps in `0..n`).
    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the track is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// A world position (`E`) in `u` of the game frame, as compared by the regions and
    /// `CarTrackProgress`.
    pub fn world_to_u(&self, p: [f32; 3]) -> [i32; 3] {
        let g = self.alignment.to_game(p);
        [
            (g[0] * U_PER_E).round() as i32,
            (g[1] * U_PER_E).round() as i32,
            (g[2] * U_PER_E).round() as i32,
        ]
    }

    /// The car position (`raw`) in `u` of the game frame.
    #[inline]
    pub fn game_position_u(&self, pos_raw: [i32; 3]) -> [i32; 3] {
        let e = [
            pos_raw[0] as f32 / (RAW_PER_U as f32 * U_PER_E),
            pos_raw[1] as f32 / (RAW_PER_U as f32 * U_PER_E),
            pos_raw[2] as f32 / (RAW_PER_U as f32 * U_PER_E),
        ];
        self.world_to_u(e)
    }

    /// Index of the region containing the point, in `u`.
    pub fn point_u_region(&self, p: [i32; 3]) -> Option<usize> {
        self.regions
            .iter()
            .position(|boxes| boxes.iter().any(|c| c.contain(p)))
    }

    /// Whether the car is in region 16 (`FUN_0047c210(0x10, …)`).
    ///
    /// The original tests only region 16, not "the first region containing the point": regions can
    /// overlap.
    pub fn in_gate_region(&self, pos_raw: [i32; 3]) -> bool {
        let p = self.game_position_u(pos_raw);
        self.regions
            .get(GATE_REGION)
            .is_some_and(|boxes| boxes.iter().any(|c| c.contain(p)))
    }

    /// The node nearest to the position (`raw`), on the `x-z` plane.
    pub fn nearest_node(&self, pos_raw: [i32; 3]) -> usize {
        ai::nearest_node(&self.nodes, pos_raw)
    }
}

/// Fits the node translation to the road: starts from the translation that puts node 0 at the app's
/// `start` and iterates an ICP against the centres of the horizontal triangles.
pub fn align_road(t: &Table, track: &Track, start: [f32; 3]) -> Option<Alignment> {
    let n = t.nodes.len();
    if n == 0 {
        return None;
    }
    // Targets: the centre of each horizontal triangle, indexed in a grid of 4 E.
    let mut targets: Vec<[f32; 2]> = Vec::new();
    for c in &track.cells {
        for tri in &c.triangles {
            if tri.plane.normal[1].abs() < 0.7 {
                continue;
            }
            let v = tri.vertices;
            targets.push([
                (v[0][0] + v[1][0] + v[2][0]) / 3.0,
                (v[0][2] + v[1][2] + v[2][2]) / 3.0,
            ]);
        }
    }
    if targets.is_empty() {
        return None;
    }
    let cell = |p: [f32; 2]| -> (i32, i32) {
        (
            (p[0] / CELL_SIDE).floor() as i32,
            (p[1] / CELL_SIDE).floor() as i32,
        )
    };
    let mut grid: HashMap<(i32, i32), Vec<[f32; 2]>> = HashMap::new();
    for a in &targets {
        grid.entry(cell(*a)).or_default().push(*a);
    }
    let nearest_neighbor = |q: [f32; 2]| -> Option<[f32; 2]> {
        let (cx, cz) = cell(q);
        let mut best = (f32::MAX, [0.0f32; 2], false);
        // A radius of 2 cells (about 8 E): the nodes are less than 2 E from the road.
        for dz in -2..=2 {
            for dx in -2..=2 {
                if let Some(v) = grid.get(&(cx + dx, cz + dz)) {
                    for a in v {
                        let d = (a[0] - q[0]).powi(2) + (a[1] - q[1]).powi(2);
                        if d < best.0 {
                            best = (d, *a, true);
                        }
                    }
                }
            }
        }
        best.2.then_some(best.1)
    };

    let points: Vec<[f32; 2]> = t
        .nodes
        .iter()
        .map(|node| {
            let c = node.center();
            [c[0] as f32 / U_PER_E, c[2] as f32 / U_PER_E]
        })
        .collect();
    let mut translation = [start[0] - points[0][0], start[2] - points[0][1]];
    let mut rms = f32::MAX;
    for iter in 0..30 {
        // Matches (the nearest target of each translated node).
        let mut pairs: Vec<([f32; 2], [f32; 2])> = Vec::with_capacity(n);
        for p in &points {
            let q = [p[0] + translation[0], p[1] + translation[1]];
            if let Some(a) = nearest_neighbor(q) {
                pairs.push((q, a));
            } else if let Some(a) = targets.iter().copied().reduce(|a, b| {
                let from = (a[0] - q[0]).powi(2) + (a[1] - q[1]).powi(2);
                let db = (b[0] - q[0]).powi(2) + (b[1] - q[1]).powi(2);
                if from <= db {
                    a
                } else {
                    b
                }
            }) {
                pairs.push((q, a));
            }
        }
        if pairs.len() < 3 {
            return None;
        }
        // The translation that best takes the `q` to their targets (mean of the residuals).
        let m = pairs.len() as f32;
        let (mut sx, mut sz) = (0.0f32, 0.0f32);
        for (q, c) in &pairs {
            sx += c[0] - q[0];
            sz += c[1] - q[1];
        }
        let (dx, dz) = (sx / m, sz / m);
        translation[0] += dx;
        translation[1] += dz;
        rms = (pairs
            .iter()
            .map(|(q, c)| (c[0] - q[0]).powi(2) + (c[1] - q[1]).powi(2))
            .sum::<f32>()
            / m)
            .sqrt();
        if dx.abs() < 1e-5 && dz.abs() < 1e-5 && iter > 2 {
            break;
        }
    }
    // The largest final distance.
    let mut maximum = 0.0f32;
    for p in &points {
        let q = [p[0] + translation[0], p[1] + translation[1]];
        if let Some(a) = nearest_neighbor(q) {
            maximum = maximum.max(((a[0] - q[0]).powi(2) + (a[1] - q[1]).powi(2)).sqrt());
        }
    }
    Some(Alignment {
        translation,
        height: start[1] - t.nodes[0].center()[1] as f32 / U_PER_E,
        rms,
        maximum,
    })
}

/// The game's alignment: the identity. The track is in the game frame (`world::Track::from_trk`),
/// so the `.trk` nodes already fall on the road.
pub fn game_alignment(t: &Table, track: &Track) -> Option<Alignment> {
    if t.nodes.is_empty() {
        return None;
    }
    let mut grid: HashMap<(i32, i32), Vec<[f32; 2]>> = HashMap::new();
    let cell = |p: [f32; 2]| -> (i32, i32) {
        (
            (p[0] / CELL_SIDE).floor() as i32,
            (p[1] / CELL_SIDE).floor() as i32,
        )
    };
    for c in &track.cells {
        for tri in &c.triangles {
            if tri.plane.normal[1].abs() < 0.7 {
                continue;
            }
            let v = tri.vertices;
            let a = [
                (v[0][0] + v[1][0] + v[2][0]) / 3.0,
                (v[0][2] + v[1][2] + v[2][2]) / 3.0,
            ];
            grid.entry(cell(a)).or_default().push(a);
        }
    }
    if grid.is_empty() {
        return None;
    }
    let (mut sum, mut n, mut maximum) = (0.0f32, 0usize, 0.0f32);
    for node in &t.nodes {
        let c = node.center();
        let q = [c[0] as f32 / U_PER_E, c[2] as f32 / U_PER_E];
        let (cx, cz) = cell(q);
        let mut best = f32::MAX;
        for dz in -2..=2 {
            for dx in -2..=2 {
                for a in grid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                    best = best.min((a[0] - q[0]).powi(2) + (a[1] - q[1]).powi(2));
                }
            }
        }
        if best < f32::MAX {
            sum += best;
            n += 1;
            maximum = maximum.max(best.sqrt());
        }
    }
    Some(Alignment {
        translation: [0.0, 0.0],
        height: 0.0,
        rms: if n > 0 { (sum / n as f32).sqrt() } else { 0.0 },
        maximum,
    })
}


#[cfg(test)]
mod region_tests {
    use super::CellRegions;

    #[test]
    fn object_search_cell_and_neighbors_by_original_order() {
        let mut g = CellRegions {
            width: 3,
            height: 3,
            origin: [0, 0],
            cells: vec![None; 9],
        };
        let center = |x: i32, z: i32| (x * 0x2000 + 0x1000, z * 0x2000 + 0x1000);
        let (x, z) = center(1, 1);
        assert_eq!(g.from_object(x, z), None, "all empty");
        g.cells[2 * 3 + 1] = Some(4);
        g.cells[3] = Some(8);
        assert_eq!(g.from_object(x, z), Some(4), "row +1 comes before column −1");
        g.cells[1] = Some(2);
        assert_eq!(g.from_object(x, z), Some(2), "row −1 comes first");
        g.cells[1 * 3 + 1] = Some(1);
        assert_eq!(g.from_object(x, z), Some(1), "the cell itself wins");
        let (_, z0) = center(0, 0);
        g.cells[0] = Some(16);
        assert_eq!(g.from_object(-0x1000, z0), Some(16));
        assert_eq!(g.from_object(-0x3000, z0), None, "two rows away: nothing");
    }
}
