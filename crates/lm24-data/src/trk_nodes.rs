//! The regions and the list of nodes of the `.trk`: what `FUN_004248d0` (`0x4248d0`) reads when the
//! track starts.
//!
//! The table is the start of the tail of the `.trk` ([`TrkFile::tail_start`]): the regions (each
//! with its boxes), then the number of nodes, a flag equal to 1, the nodes (132 bytes each), and 1
//! final byte. A node has 8 points, 8 `i32` and 4 bytes (flags, pit lane, kind and recommended
//! speed).

use crate::trk::TrkFile;

/// The size of a node record in the file: 132 B (`32 u32 + 4 u8`).
pub const NODE_SIZE: usize = 132;
/// The 8 points of `i32` of the node.
pub const POINTS_PER_NODE: usize = 8;
/// The size of a region box: 4 `i32` (`xmin, xmax, zmin, zmax`), in `u`.
pub const BOX_SIZE: usize = 16;
/// The offset of the flag, equal to 1, after the number of nodes.
pub const TABLE_FLAG: i16 = 1;

/// A region box: `{xmin, xmax, zmin, zmax}` in `u` (the car position `>> 6`), with the ends already
/// normalised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Box {
    pub xmin: i32,
    pub xmax: i32,
    pub zmin: i32,
    pub zmax: i32,
}

impl Box {
    /// Builds the box from the 4 raw `i32` (file order `(xmin, xmax, zmin, zmax)`; swapped ends are
    /// normalised).
    pub fn from_fields(fields: [i32; 4]) -> Self {
        Box {
            xmin: fields[0].min(fields[1]),
            xmax: fields[0].max(fields[1]),
            zmin: fields[2].min(fields[3]),
            zmax: fields[2].max(fields[3]),
        }
    }

    /// Is the point (in `u`) inside the box? (`FUN_0047c210`).
    #[inline]
    pub fn contain(&self, p: [i32; 3]) -> bool {
        self.xmin <= p[0] && p[0] <= self.xmax && self.zmin <= p[2] && p[2] <= self.zmax
    }
}

/// A region: the boxes that form it plus the extra `u32`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// The boxes, in `u`.
    pub boxes: Vec<Box>,
    /// The `u32` after the boxes (`DAT_006FB784[i].+4 = extra & 0xFFFFFFF8`).
    pub extra: u32,
}

/// A node of the file (the record of 132 B).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileNode {
    /// The 8 points `(x, y, z)` in `u` (`+0x00..+0x5f`).
    pub points: [[i32; 3]; POINTS_PER_NODE],
    /// The 8 `i32` at `+0x60`.
    pub tail_i32: [i32; 8],
    /// The 4 bytes at `+0x80` (the last one gives the speed).
    pub tail_u8: [u8; 4],
}

impl FileNode {
    /// The centre of the node: the mean of the first two points (`FUN_004248d0`; `(a + b) >> 1`).
    /// In `u`.
    pub fn center(&self) -> [i32; 3] {
        [
            ((self.points[0][0] as i64 + self.points[1][0] as i64) >> 1) as i32,
            ((self.points[0][1] as i64 + self.points[1][1] as i64) >> 1) as i32,
            ((self.points[0][2] as i64 + self.points[1][2] as i64) >> 1) as i32,
        ]
    }

    /// The run-time `node+0x44`: the 2nd `i32` of the tail (`0x42553f` → `0x425557`). It is the
    /// length of the node.
    #[inline]
    pub fn length_44(&self) -> i32 {
        self.tail_i32[1]
    }

    /// The point of lane `v` (0 = `+0x24..+0x28` ← point 4, 1 = `+0x2a..+0x2e` ← point 5), in `u`:
    /// the centre plus the stored offset.
    pub fn lane_point(&self, v: usize) -> [i32; 3] {
        let c = self.center();
        let p = self.points[4 + v.min(1)];
        std::array::from_fn(|k| c[k].wrapping_add(i32::from(p[k].wrapping_sub(c[k]) as i16)))
    }

    /// Byte `+0x83` of the node: the source of the recommended speed.
    #[inline]
    pub fn b4(&self) -> u8 {
        self.tail_u8[3]
    }

    /// `+0x81` → run-time `node+0x4d`: the node belongs to the pit lane (`!= 0`).
    #[inline]
    pub fn from_pits_lane(&self) -> bool {
        self.tail_u8[1] != 0
    }

    /// `+0x82` → run-time `node+0x4c`, as it is in the file (before the `+0x10` of the nodes near
    /// the pits; see [`Table::runtime_flags`]).
    #[inline]
    pub fn flags(&self) -> u8 {
        self.tail_u8[2]
    }

    /// The recommended speed (the `+0x5c` of the run-time node), from byte `+0x83`.
    pub fn speed(&self) -> i32 {
        b4_speed(self.b4())
    }
}

/// The formula of the recommended speed, see [`FileNode::speed`]. `200` → `0xAB4A` (the "no limit"
/// marker).
#[inline]
pub fn b4_speed(b4: u8) -> i32 {
    let a = (b4 as i64 * 2 * 1000 * 185) / 3600;
    ((a * 64) / 30) as i32
}

/// Error reading the table of the `.trk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorTable {
    /// The file has no tail (or it is too short).
    WithoutTail { len: usize },
    /// The table left the file.
    Truncated { at: usize },
    /// The count of regions or nodes is absurd.
    InvalidCount { regions: u32, nodes: i32 },
    /// The flag after the number of nodes is not 1.
    InvalidFlag { flag: i16, at: usize },
}

impl std::fmt::Display for ErrorTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorTable::WithoutTail { len } => write!(f, "the file has no tail ({len} bytes)"),
            ErrorTable::Truncated { at } => write!(f, "the table leaves the file ({at:#x})"),
            ErrorTable::InvalidCount { regions, nodes } => {
                write!(f, "invalid counts: {regions} regions, {nodes} nodes")
            }
            ErrorTable::InvalidFlag { flag, at } => {
                write!(f, "the table flag at {at:#x} is {flag} (expected 1)")
            }
        }
    }
}

impl std::error::Error for ErrorTable {}

/// The table of regions and nodes of a track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The offset of the `u32` with the number of regions.
    pub offset: usize,
    /// The offset after the final byte of the table (the start of the sound samples).
    pub end: usize,
    /// The regions, in file order.
    pub regions: Vec<Region>,
    /// The nodes, in order (the index is the game's node).
    pub nodes: Vec<FileNode>,
    /// The final byte of the table: `FUN_004248d0` stores `!= 0` in `DAT_006c1aac`, which
    /// `AiSenseTrack` reads.
    pub byte_1aac: u8,
}

impl Table {
    /// Reads the table from the start of the tail of the `.trk` ([`TrkFile::tail_start`]).
    pub fn from_trk(t: &TrkFile) -> Result<Self, ErrorTable> {
        let b = t.bytes();
        let offset = t.tail_start;
        if offset + 8 > b.len() {
            return Err(ErrorTable::WithoutTail { len: b.len() });
        }
        let n_reg = u32_le(b, offset) as usize;
        if n_reg == 0 || n_reg > 0x1000 {
            return Err(ErrorTable::InvalidCount {
                regions: n_reg as u32,
                nodes: 0,
            });
        }
        let mut p = offset + 4;
        let mut regions = Vec::with_capacity(n_reg);
        for _ in 0..n_reg {
            if p + 8 > b.len() {
                return Err(ErrorTable::Truncated { at: p });
            }
            let m = u32_le(b, p) as usize;
            p += 4;
            // A region cannot have more boxes than the file has bytes.
            if m > b.len() / BOX_SIZE {
                return Err(ErrorTable::Truncated { at: p });
            }
            if p + m * BOX_SIZE + 4 > b.len() {
                return Err(ErrorTable::Truncated { at: p });
            }
            let mut boxes = Vec::with_capacity(m);
            for _ in 0..m {
                let fields = [
                    i32_le(b, p),
                    i32_le(b, p + 4),
                    i32_le(b, p + 8),
                    i32_le(b, p + 12),
                ];
                boxes.push(Box::from_fields(fields));
                p += BOX_SIZE;
            }
            let extra = u32_le(b, p);
            p += 4;
            regions.push(Region { boxes, extra });
        }
        // Part B (4 ints per region) and part C (2 ints per region).
        p += n_reg * 16 + n_reg * 8;
        if p + 4 > b.len() {
            return Err(ErrorTable::Truncated { at: p });
        }
        let n_nodes = i16::from_le_bytes([b[p], b[p + 1]]);
        let flag = i16::from_le_bytes([b[p + 2], b[p + 3]]);
        if n_nodes < 1 || n_nodes > 2000 {
            return Err(ErrorTable::InvalidCount {
                regions: n_reg as u32,
                nodes: n_nodes as i32,
            });
        }
        if flag != TABLE_FLAG {
            return Err(ErrorTable::InvalidFlag { flag, at: p + 2 });
        }
        let n_nodes = n_nodes as usize;
        p += 4;
        let node_end = p + n_nodes * NODE_SIZE;
        if node_end > b.len() {
            return Err(ErrorTable::Truncated { at: p });
        }
        let mut nodes = Vec::with_capacity(n_nodes);
        for _ in 0..n_nodes {
            let mut points = [[0i32; 3]; POINTS_PER_NODE];
            for (i, point) in points.iter_mut().enumerate() {
                let q = p + i * 12;
                *point = [i32_le(b, q), i32_le(b, q + 4), i32_le(b, q + 8)];
            }
            let mut tail_i32 = [0i32; 8];
            for (i, v) in tail_i32.iter_mut().enumerate() {
                *v = i32_le(b, p + 96 + i * 4);
            }
            let mut tail_u8 = [0u8; 4];
            tail_u8.copy_from_slice(&b[p + 128..p + 132]);
            nodes.push(FileNode {
                points,
                tail_i32,
                tail_u8,
            });
            p += NODE_SIZE;
        }
        // The final byte of the table (`DAT_006c1aac`).
        let end = p + 1;
        if end > b.len() {
            return Err(ErrorTable::Truncated { at: p });
        }
        Ok(Table {
            offset,
            end,
            regions,
            nodes,
            byte_1aac: b[p],
        })
    }

    /// The nodes for the distance of `CarTrackProgress` ([`crate::car_race::LapNode`]): the two
    /// lanes and `+0x52` = `Σ +0x44` of the previous nodes ÷ 92.
    pub fn in_from_lap(&self) -> Vec<crate::car_race::LapNode> {
        let mut sum = 0i32;
        self.nodes
            .iter()
            .map(|node| {
                let base_52 = div_4248d0(sum) as i16;
                sum = sum.wrapping_add(node.length_44());
                crate::car_race::LapNode {
                    lanes: [node.lane_point(0), node.lane_point(1)],
                    base_52,
                }
            })
            .collect()
    }

    /// `DAT_006c1aa8`: `Σ +0x44 ÷ 92 + 1` (`FUN_004248d0` `0x425829..0x425840`), the lap length in
    /// the units of `+0x264c`.
    pub fn length_1aa8(&self) -> i32 {
        let sum = self.nodes.iter().fold(0i32, |s, node| s.wrapping_add(node.length_44()));
        div_4248d0(sum).wrapping_add(1)
    }

    /// The number of nodes.
    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Is the table empty?
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The pit table (`0x4bc82c + i·4`, `FUN_004248d0` `0x42572f..0x42575e`): the nodes whose
    /// `+0x4c` in the file is `4` or `8`, in order.
    pub fn pits(&self) -> Vec<usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n.flags(), 4 | 8))
            .map(|(i, _)| i)
            .collect()
    }

    /// The run-time `node+0x4c` (`FUN_004248d0`): the byte of the file, plus `0x10` if some node at
    /// `−4..=+4` (wrapping around) belongs to the pits.
    pub fn runtime_flags(&self) -> Vec<u8> {
        let n = self.nodes.len() as i64;
        (0..n)
            .map(|i| {
                let near = (-4..=4).any(|d| self.nodes[(i + d).rem_euclid(n) as usize].from_pits_lane());
                let b = self.nodes[i as usize].flags();
                if near {
                    b.wrapping_add(0x10)
                } else {
                    b
                }
            })
            .collect()
    }
}

/// The divisor of `FUN_004248d0` (`[0x49adc4] = 92`).
pub const DIVIDER_4248D0: i32 = 92;

/// `IDIV [0x49adc4]` / `SAR EDX,0x1f` / `ADD EAX,EDX`: the truncated quotient, minus 1 when the
/// remainder is negative.
fn div_4248d0(s: i32) -> i32 {
    let q = s.wrapping_div(DIVIDER_4248D0);
    let r = s.wrapping_rem(DIVIDER_4248D0);
    q.wrapping_add(r >> 31)
}

#[inline]
fn u32_le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

#[inline]
fn i32_le(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
