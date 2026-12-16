//! The computed starting grid: `FUN_00420fa0` (distance and node-by-node step back) and
//! `FUN_00421470` (position and heading) of `lemans.exe`.
//!
//! The game does not store starting positions: it computes them from the node list
//! (`DAT_006c1ab4`). Everything here is in the game frame and in `u` (positions in `raw` = `u ×
//! 64`), with the original's integer arithmetic.
//!
//! For each car:
//!
//! 1. Distance back (`FUN_00420fa0`): `d = (number of cars − 1 − slot) × spacing + recoil +
//!   node[0].length`.
//! 2. From node 0, while `length(node) <= d`, subtract it and go back one node. What is left is the
//!   rest.
//! 3. The side comes from the slot's parity: even → weights `(a, b) = (2, 6)`, odd → `(6, 2)`.
//! 4. The position (`FUN_00421470`) is interpolated between the node edges, slid back by the rest.

use lm24_data::trk_nodes::{FileNode, Table};

/// Spacing between slots and base recoil (`DAT_004bcc38` / `DAT_004bcc34`), in `u`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSpacing {
    /// Distance between two consecutive slots (`DAT_004bcc38`).
    pub spacing: i32,
    /// How far the front slot is behind the line (`DAT_004bcc34`).
    pub recoil: i32,
}

impl GridSpacing {
    /// Practice (session type 0, `0x425b50`) and the attract mode (8) keep the values
    /// `ArdSetup.SetupRace` writes before the `switch` (`0x4236e7`/`0x4236f1`): 3700 / 3700.
    pub const PRACTICE: Self = Self {
        spacing: 3700,
        recoil: 3700,
    };

    /// Values per session type (`DAT_006ea98c`): each variant writes `[0x4bcc38]`/`[0x4bcc34]` over
    /// the initial `0xe74/0xe74`.
    pub fn from_session(kind: u8, n_cars: i32, lap_length: i32) -> Option<Self> {
        Some(match kind {
            0 | 7 | 8 => Self::PRACTICE,
            1..=4 => Self {
                spacing: 7400,
                recoil: 3700,
            },
            5 => Self {
                spacing: 3700,
                recoil: 55500,
            },
            9 => Self {
                spacing: 18500,
                recoil: 3700,
            },
            10 | 11 => Self {
                // `0x4264d9`: `IDIV`, then `SAR EDX,0x1f` / `ADD EAX,EDX` adds the sign of the
                // remainder.
                spacing: {
                    let q = lap_length.wrapping_div(n_cars + 2);
                    let r = lap_length.wrapping_rem(n_cars + 2);
                    q.wrapping_add(r >> 31).wrapping_mul(0xb9)
                },
                recoil: 9250,
            },
            _ => return None,
        })
    }
}

/// A car's grid slot, in the game frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaceInGrid {
    /// The car's node (`car+0x540`/`+0x53c`).
    pub node: usize,
    /// What is left of the distance after stepping back (in `u`).
    pub rest: i32,
    /// Side weights (`(2, 6)` even, `(6, 2)` odd).
    pub weights: (i32, i32),
    /// Position in `raw` (`u × 64`), without the noise and the car's share of `y`.
    pub pos_raw: [i32; 3],
    /// Node heading (`+0x4e`), 4096 = one turn.
    pub angle: i16,
}

impl PlaceInGrid {
    /// Position in `u` (`raw ÷ 64`, with fraction).
    pub fn pos_u(&self) -> [f64; 3] {
        self.pos_raw.map(|v| v as f64 / 64.0)
    }

    /// The car's front `(x, z)` (local `z` of matrix `car+0xa4`): `(−cos θ, −sin θ)`.
    pub fn front(&self) -> [f32; 2] {
        let t = self.angle as f64 * std::f64::consts::TAU / 4096.0;
        [(-t.cos()) as f32, (-t.sin()) as f32]
    }
}

/// What the placement reads from each runtime node (100 B): the centre, the edges `+0x0c`/`+0x18`
/// (`i16`), the length `+0x44` and the angle `+0x4e`.
#[derive(Debug, Clone, Copy)]
struct GridNode {
    center: [i32; 3],
    edge0: [i16; 3],
    edge1: [i16; 3],
    length: i32,
    angle: i16,
}

impl GridNode {
    /// The constructor (`FUN_004248d0`): edges are `point − center` in 16 bits; the first `i32` at
    /// `+0x60` of the record is the angle (`+0x4e`) and the second the length (`+0x44`).
    fn from_file(n: &FileNode) -> Self {
        let c = n.center();
        let edge = |p: [i32; 3]| [0, 1, 2].map(|k| p[k].wrapping_sub(c[k]) as i16);
        Self {
            center: c,
            edge0: edge(n.points[0]),
            edge1: edge(n.points[1]),
            length: n.tail_i32[1],
            angle: n.tail_i32[0] as i16,
        }
    }
}

/// The game's division: `IDIV`, then `+ (rest >> 31)`, which rounds down for a positive divisor.
/// Returns 0 for divisor 0.
fn game_div(a: i32, b: i32) -> i32 {
    if b == 0 {
        return 0;
    }
    a.wrapping_div(b).wrapping_add(a.wrapping_rem(b) >> 31)
}

/// An edge (axis `k`) slid from node `n` towards the previous node `p` by `rest`.
fn slided_edge(n: &GridNode, p: &GridNode, bn: i16, bp: i16, k: usize, rest: i32) -> i32 {
    // The edge difference in 16 bits (`(short)(bp − bn)`), then the centre difference.
    let delta = (bp.wrapping_sub(bn) as i32)
        .wrapping_add(p.center[k])
        .wrapping_sub(n.center[k]);
    (bn as i32)
        .wrapping_add(n.center[k])
        .wrapping_add(game_div(delta.wrapping_mul(rest), n.length))
}

/// The slot of car `slot` in a grid of `n_cars`, with the session's spacing.
///
/// The slot is the car's position in list `DAT_006eacf8` (`FUN_00425ad0`); slot `n_cars − 1` is the
/// front one.
pub fn place_in_grid(
    table: &Table,
    n_cars: i32,
    slot: i32,
    esp: GridSpacing,
) -> Option<PlaceInGrid> {
    let nodes: Vec<GridNode> = table.nodes.iter().map(GridNode::from_file).collect();
    let total = nodes.len();
    if total == 0 {
        return None;
    }
    // 1. Distance back (`FUN_00420fa0`).
    let mut d = (n_cars - 1 - slot)
        .wrapping_mul(esp.spacing)
        .wrapping_add(esp.recoil)
        .wrapping_add(nodes[0].length);
    // 2. Step back node by node (wrapping from 0 to the last). The lap cap only guards against a
    //   table with zero lengths.
    let mut node = 0usize;
    let mut guard = 0usize;
    while nodes[node].length <= d && guard < total * 64 {
        d -= nodes[node].length;
        node = if node == 0 { total - 1 } else { node - 1 };
        guard += 1;
    }
    // 3. The side.
    let (a, b) = if slot & 1 == 0 { (2, 6) } else { (6, 2) };
    // 4. The position (`FUN_00421470` with both nodes equal).
    let n = &nodes[node];
    let p = &nodes[if node == 0 { total - 1 } else { node - 1 }];
    let mut pos_raw = [0i32; 3];
    for (k, v) in pos_raw.iter_mut().enumerate() {
        let i1 = slided_edge(n, p, n.edge1[k], p.edge1[k], k, d);
        let i0 = slided_edge(n, p, n.edge0[k], p.edge0[k], k, d);
        let m1 = i1.wrapping_add(i1) >> 1;
        let m0 = i0.wrapping_add(i0) >> 1;
        *v = m1
            .wrapping_mul(a)
            .wrapping_add(m0.wrapping_mul(b))
            .wrapping_mul(8);
    }
    Some(PlaceInGrid {
        node,
        rest: d,
        weights: (a, b),
        pos_raw,
        angle: n.angle,
    })
}

/// The position at a node, without sliding: `FUN_00421470(car, node, node, a, b, 0)` as called by
/// the repositioning code (`0x4205c0`).
pub fn place_in_node(table: &Table, node: usize, weights: (i32, i32)) -> Option<PlaceInGrid> {
    let n = GridNode::from_file(table.nodes.get(node)?);
    let (a, b) = weights;
    let pos_raw = std::array::from_fn(|k| {
        let i1 = (n.edge1[k] as i32).wrapping_add(n.center[k]);
        let i0 = (n.edge0[k] as i32).wrapping_add(n.center[k]);
        (i1.wrapping_add(i1) >> 1)
            .wrapping_mul(a)
            .wrapping_add((i0.wrapping_add(i0) >> 1).wrapping_mul(b))
            .wrapping_mul(8)
    });
    Some(PlaceInGrid {
        node,
        rest: 0,
        weights,
        pos_raw,
        angle: n.angle,
    })
}

/// Maximum number of cars created by the `CAR` command (`FUN_00489240`: only while `DAT_006c235c <
/// 0x30`).
pub const CAR_MAXIMUM: usize = 0x30;

/// The id of a car from its name `LMCARnn` (`FUN_00489240`: `+0x5b4 = (name[5] − '0')·10 + name[6]
/// − '0'`). `None` for names under 7 bytes.
pub fn name_id(name: &str) -> Option<u32> {
    let b = name.as_bytes();
    if b.len() < 7 {
        return None;
    }
    let v = (i32::from(b[5]) - 0x30) * 10 - 0x30 + i32::from(b[6]);
    Some(v as u32)
}

/// A race car: its id and grid slot (`car+0x2144`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridCar {
    /// Model id (`+0x5b4`, the `nn` of `LMCARnn`).
    pub id: u32,
    /// Slot (`+0x2144`): `n − 1` is the front one.
    pub slot: i32,
}

/// The cars of a race in the game's order, with the slot of each.
///
/// - `list` is `DAT_006eac38[0..DAT_006eac34]` (the frontend's `+0x20c84`, ascending);
/// - `order` is `DAT_006eacf8`, the starting order.
pub fn race_cars(list: &[u32], order: &[u32], ls_ids: &[u32]) -> Vec<GridCar> {
    let mut cars = created_cars(list, ls_ids);
    let n = cars.len();
    for (i, car) in cars.iter_mut().enumerate() {
        let Some(&searched) = list.get(i) else {
            continue;
        };
        for (c, &o) in order.iter().take(n).enumerate() {
            if o == searched {
                car.slot = c as i32;
            }
        }
    }
    cars
}

/// Steps 1 and 2 of [`race_cars`]: the cars created (`FUN_00489240`), each in its creation slot
/// (`+0x2144 = DAT_006c235c`, `0x489c82`). This is the grid of type 8, whose `FUN_00423450` does
/// not reorder.
pub fn created_cars(list: &[u32], ls_ids: &[u32]) -> Vec<GridCar> {
    let mut cars: Vec<GridCar> = Vec::new();
    for &id in ls_ids {
        if cars.len() >= CAR_MAXIMUM {
            break;
        }
        if list.contains(&id) {
            let slot = cars.len() as i32;
            cars.push(GridCar { id, slot });
        }
    }
    cars
}

/// Which car is the player's (`FUN_00425b50`: the car `i` with `DAT_006eac38[i] == DAT_006eadb8`).
/// The last match wins.
pub fn player_car(list: &[u32], n_cars: usize, player: u32) -> Option<usize> {
    (0..n_cars).rev().find(|&i| list.get(i) == Some(&player))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_exits_from_name_digits() {
        assert_eq!(name_id("LMCAR02"), Some(2));
        assert_eq!(name_id("LMCAR81"), Some(81));
        assert_eq!(name_id("LMCAR"), None);
    }

    #[test]
    fn only_enter_list_cars_by_ls_order_and_slot_comes_from_order() {
        let ls = [1, 2, 3, 4, 5, 8, 9];
        let list = [3, 2, 8];
        let order = [8, 3, 2];
        let c = race_cars(&[2, 3, 8], &order, &ls);
        assert_eq!(
            c,
            vec![
                GridCar { id: 2, slot: 2 },
                GridCar { id: 3, slot: 1 },
                GridCar { id: 8, slot: 0 },
            ]
        );
        let d = race_cars(&list, &order, &ls);
        assert_eq!(d[0], GridCar { id: 2, slot: 1 });
        assert_eq!(d[1], GridCar { id: 3, slot: 2 });
        assert_eq!(player_car(&[2, 3, 8], 3, 2), Some(0));
        assert_eq!(player_car(&[2, 3, 8], 3, 5), None);
    }

    #[test]
    fn without_find_in_order_stays_creation_slot_and_cap_and_0x30() {
        let ls: Vec<u32> = (1..=60).collect();
        let c = race_cars(&ls, &[], &ls);
        assert_eq!(c.len(), CAR_MAXIMUM);
        assert_eq!(c[5].slot, 5);
    }

    #[test]
    fn session_kind_7_uses_3700_and_3700() {
        assert_eq!(
            GridSpacing::from_session(7, 1, 0),
            Some(GridSpacing::PRACTICE)
        );
    }

    fn node(c: [i32; 3], side: i32, length: i32, angle: i32) -> FileNode {
        let mut points = [c; 8];
        points[0] = [c[0] - side, c[1], c[2]];
        points[1] = [c[0] + side, c[1], c[2]];
        let mut tail_i32 = [0; 8];
        tail_i32[0] = angle;
        tail_i32[1] = length;
        FileNode {
            points,
            tail_i32,
            tail_u8: [0; 4],
        }
    }

    fn straight() -> Table {
        let nodes = (0..10)
            .map(|i| node([0, 0, i * 1000], 100, 1000, 0))
            .collect();
        Table {
            offset: 0,
            end: 0,
            regions: Vec::new(),
            nodes,
            byte_1aac: 0,
        }
    }

    #[test]
    fn division_rounds_to_low() {
        assert_eq!(game_div(7, 2), 3);
        assert_eq!(game_div(-7, 2), -4);
        assert_eq!(game_div(-8, 2), -4);
        assert_eq!(game_div(5, 0), 0);
    }

    #[test]
    fn one_car_moves_back_spacing_and_recoil_leave_of_in_0() {
        let l = place_in_grid(&straight(), 1, 0, GridSpacing::PRACTICE).unwrap();
        assert_eq!(l.node, 6);
        assert_eq!(l.rest, 700);
        assert_eq!(l.weights, (2, 6));
        assert_eq!(l.pos_raw, [-50 * 64, 0, 5300 * 64]);
    }

    #[test]
    fn odd_slot_stays_of_other_side_and_of_front_moves_back_minus() {
        let esp = GridSpacing::PRACTICE;
        let behind = place_in_grid(&straight(), 2, 0, esp).unwrap();
        let front = place_in_grid(&straight(), 2, 1, esp).unwrap();
        assert_eq!(front.weights, (6, 2));
        assert_eq!(front.pos_raw[0], 50 * 64);
        assert_eq!(behind.pos_raw[0], -50 * 64);
        assert_eq!((front.pos_raw[2] - behind.pos_raw[2]) / 64, 3700);
    }

    #[test]
    fn front_is_minus_cos_minus_sin() {
        let l = PlaceInGrid {
            node: 0,
            rest: 0,
            weights: (4, 4),
            pos_raw: [0; 3],
            angle: 1517,
        };
        let f = l.front();
        assert_eq!(
            ((f[0] * 4096.0).round(), (f[1] * 4096.0).round()),
            (2811.0, -2979.0)
        );
    }

    #[test]
    fn sessions() {
        assert_eq!(
            GridSpacing::from_session(0, 1, 0),
            Some(GridSpacing::PRACTICE)
        );
        assert_eq!(
            GridSpacing::from_session(5, 24, 0).unwrap().recoil,
            55500
        );
        assert_eq!(
            GridSpacing::from_session(10, 8, 100_000)
                .unwrap()
                .spacing,
            10_000 * 185
        );
        assert_eq!(GridSpacing::from_session(6, 1, 0), None);
    }
}
