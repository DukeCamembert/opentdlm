//! The remaining fields of the track `.trk`: the colour palette of the mesh, the sub-fields of the
//! face, the light records and the 4 lists of the cell.
//!
//! The mesh is read with the layout of the mesh constructor `FUN_00453ac0` (see
//! `crate::lmcars_body::walk_mesh_layout` for the car variant). The face vertices point into the
//! palette, which the engine fills from the colour records of the file and lights every frame.

use crate::trk::{CellMesh, MeshFace, TrkFile};

//
// Constants of the layout of the mesh constructor (`FUN_00453ac0`, `param_5 == 0`)
//

/// The 4-byte field before the vertex count (the world coordinate of the column), the same as
/// `crate::trk::MESH_COUNT_OFFSET`.
pub const MESH_FIELD_BEFORE_COUNT: usize = 4;

/// Size of a vertex in the file: `3 × u32` (12 B).
pub const MESH_VERTEX_LEN: usize = 12;

/// Size of the box (6 `i16` = 12 B) after the vertices.
pub const MESH_BOUNDS_LEN: usize = 12;

/// Size of a face record for the track (`param_5 == 0`).
pub const FACE_RECORD_LEN: usize = 0x1C;

/// Size of a record of the object list (`0x24`).
pub const OBJECT_RECORD_LEN: usize = 0x24;

/// Size of a record of the 8-byte list (`F`).
pub const LIST8_RECORD_LEN: usize = 8;

/// Size of a face vertex (`0x14`).
pub const FACE_VERTEX_LEN: usize = 0x14;

/// How many `i16` are read at the end of the constructor (15 × 2 = 30 B).
pub const MESH_TAIL_SHORTS: usize = 15;

/// Size of a colour record of the file (`[r, g, b, index]`).
pub const PALETTE_RECORD_SIZE: usize = 4;

/// Width (in columns) with which the light block is drawn (`FUN_0041b5b0`).
pub const LIGHT_IMAGE_WIDTH: usize = 0x40;

//
// The walk of the layout of the cell mesh
//

/// The counts the mesh constructor (`FUN_00453ac0`) reads from a cell, in file order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MeshCounts {
    /// `n`: number of vertices (`u16`).
    pub vertices: usize,
    /// `m`: number of faces (`i16`).
    pub faces: i16,
    /// `k`: number of objects (`i16`, records of `0x24`).
    pub objects: i16,
    /// `F`: count of the 8-byte records (`u8`).
    pub list8: u8,
    /// `V`: number of face vertices (`i16`).
    pub face_vertices: i16,
    /// `a` (`== c44`): `u32` without data in the file.
    pub c44: u32,
    /// `b` (`== c48`): size of the colour palette (the palette in memory has `palette_size × 4`
    /// bytes).
    pub palette_size: u32,
    /// `c` (`== c52`): number of groups of `0xC` records (the coloured objects).
    pub shade_groups: i16,
    /// `d` (`== c4c`): count of the next block (`× 2` bytes).
    pub c4c: i16,
    /// `e` (`== c4e`): count of the next block (`× 2` or `× 1` bytes).
    pub c4e: i16,
    /// `ca`: number of colour records of the file (`i16`, `ca × 4` bytes) that fill the palette
    /// (see [`PaletteRecord`]).
    pub palette_records: i16,
    /// `g` (`== c50`): count of the last block (`× 4` bytes).
    pub c50: i16,
    /// The 15 final `i16`.
    pub tail: [i16; MESH_TAIL_SHORTS],
}

/// The result of walking the layout of a cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshFields {
    /// Where the walk started (the 1st of the 4 bytes of the column).
    pub start: usize,
    /// Where it ended (the offset right after the last `i16`).
    pub end: usize,
    /// The counts read.
    pub counts: MeshCounts,
    /// Offset, in the file, of the 1st colour record (`None` if `ca == 0`).
    pub palette_records_at: Option<usize>,
    /// Offset of the 1st colour group of `c52` (`None` if `c52 <= 0`).
    pub shade_groups_at: Option<usize>,
    /// Offset of the 1st `g` record (`c50`, 4 B `R,G,B,index`; `None` if `g <= 0`).
    pub c50_at: Option<usize>,
}

impl MeshFields {
    /// The bytes consumed by the walk.
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    /// Is the walk empty?
    pub fn is_empty(&self) -> bool {
        self.end == self.start
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn i16_at(b: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([b[at], b[at + 1]])
}

/// Walks the layout of the mesh constructor (`FUN_00453ac0`, track case, `param_5 == 0`) over the
/// payload of a cell record.
pub fn walk_cell_mesh(data: &[u8], rec: &crate::trk::CellRecord) -> Option<MeshFields> {
    walk_mesh_at(data, rec.payload.start, rec.payload.end)
}

/// Walks the layout from `start`, limited to `[start, limit)`, in the order of the code
/// (`FUN_00453ac0`).
pub fn walk_mesh_at(data: &[u8], start: usize, limit: usize) -> Option<MeshFields> {
    let b = data;
    let limit = limit.min(b.len());
    let mut p = start + MESH_FIELD_BEFORE_COUNT;
    let need = |p: usize, n: usize| -> Option<()> { (p + n <= limit).then_some(()) };

    need(p, 4)?;
    let n_raw = u32_at(b, p);
    p += 4;
    let n = n_raw as u16 as usize;
    let mut counts = MeshCounts {
        vertices: n,
        ..Default::default()
    };
    if n_raw as u16 == 0 {
        return Some(MeshFields {
            start,
            end: p,
            counts,
            palette_records_at: None,
            shade_groups_at: None,
            c50_at: None,
        });
    }

    // n vertices of 12 B.
    p = p.checked_add(n.checked_mul(MESH_VERTEX_LEN)?)?;
    need(p, MESH_BOUNDS_LEN)?;
    p += MESH_BOUNDS_LEN;

    // m faces of 0x1C.
    need(p, 4)?;
    counts.faces = u32_at(b, p) as u16 as i16;
    p += 4;
    if counts.faces > 0 {
        p = p.checked_add(counts.faces as usize * FACE_RECORD_LEN)?;
    }

    // k objects of 0x24.
    need(p, 4)?;
    counts.objects = u32_at(b, p) as u16 as i16;
    p += 4;
    if counts.objects > 0 {
        p = p.checked_add(counts.objects as usize * OBJECT_RECORD_LEN)?;
    }

    // F records of 8 B (only the low 8 bits of the `u32` count).
    need(p, 4)?;
    counts.list8 = (u32_at(b, p) & 0xFF) as u8;
    p += 4;
    if counts.list8 != 0 {
        p = p.checked_add(counts.list8 as usize * LIST8_RECORD_LEN)?;
    }

    // V face vertices of 0x14.
    need(p, 4)?;
    counts.face_vertices = u32_at(b, p) as u16 as i16;
    p += 4;
    if counts.face_vertices > 0 {
        p = p.checked_add(counts.face_vertices as usize * FACE_VERTEX_LEN)?;
    }

    // a, b: two `u32` without data in the file.
    need(p, 8)?;
    counts.c44 = u32_at(b, p);
    counts.palette_size = u32_at(b, p + 4);
    p += 8;

    // c: groups of records (i16 + 4 bytes + n×2 bytes).
    need(p, 2)?;
    counts.shade_groups = i16_at(b, p);
    p += 2;
    let shade_groups_at = (counts.shade_groups > 0).then_some(p);
    if counts.shade_groups > 0 {
        for _ in 0..counts.shade_groups as usize {
            need(p, 6)?;
            let v = i16_at(b, p);
            p += 6;
            if v > 0 {
                p = p.checked_add(v as usize * 2)?;
            }
        }
    }

    // d: d × 2 bytes.
    need(p, 2)?;
    counts.c4c = i16_at(b, p);
    p += 2;
    if counts.c4c > 0 {
        p = p.checked_add(counts.c4c as usize * 2)?;
    }

    // e: if d == 0, e × 2 bytes; otherwise e bytes.
    need(p, 2)?;
    counts.c4e = i16_at(b, p);
    p += 2;
    if counts.c4e > 0 {
        if counts.c4c == 0 {
            p = p.checked_add(counts.c4e as usize * 2)?;
        } else {
            p = p.checked_add(counts.c4e as usize)?;
        }
    }

    // ca: the colour records (4 B each), which fill the palette.
    need(p, 2)?;
    counts.palette_records = i16_at(b, p);
    p += 2;
    let mut palette_records_at = None;
    if counts.palette_records > 0 {
        palette_records_at = Some(p);
        p = p.checked_add(counts.palette_records as usize * PALETTE_RECORD_SIZE)?;
    }

    // g: g × 4 bytes.
    need(p, 2)?;
    counts.c50 = i16_at(b, p);
    p += 2;
    let c50_at = (counts.c50 > 0).then_some(p);
    if counts.c50 > 0 {
        p = p.checked_add(counts.c50 as usize * 4)?;
    }

    // 15 final i16.
    need(p, MESH_TAIL_SHORTS * 2)?;
    for k in 0..MESH_TAIL_SHORTS {
        counts.tail[k] = i16_at(b, p + k * 2);
    }
    p += MESH_TAIL_SHORTS * 2;

    need(p, 0)?;
    Some(MeshFields {
        start,
        end: p,
        counts,
        palette_records_at,
        shade_groups_at,
        c50_at,
    })
}

//
// The colour palette
//

/// A colour record of the file (4 bytes): `[r, g, b, index]`. The constructor calls `FUN_00455540`,
/// which does `palette[index] = (r, g, b)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteRecord {
    /// The index in the palette (the 4th byte of the record).
    pub index: u8,
    /// The colour (`r, g, b`), as it is in the file.
    pub rgb: [u8; 3],
}

/// Reads the colour records (`ca`) of a mesh, in file order. Empty if the walk does not find them.
pub fn palette_records(data: &[u8], fields: &MeshFields) -> Vec<PaletteRecord> {
    let Some(at) = fields.palette_records_at else {
        return Vec::new();
    };
    let n = fields.counts.palette_records.max(0) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let o = at + i * PALETTE_RECORD_SIZE;
        if o + PALETTE_RECORD_SIZE > data.len() {
            break;
        }
        out.push(PaletteRecord {
            index: data[o + 3],
            rgb: [data[o], data[o + 1], data[o + 2]],
        });
    }
    out
}

/// The colour groups of `c52` of a track mesh (`i16 n` + `R,G,B,flag` + `n` `u16`), the stream
/// `FUN_0045e870` (`0x45e870`) applies.
pub fn shade_groups(data: &[u8], fields: &MeshFields) -> Vec<crate::lmcars_body::ColorGroup> {
    let Some(mut p) = fields.shade_groups_at else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for _ in 0..fields.counts.shade_groups.max(0) {
        if p + 6 > data.len() {
            break;
        }
        let n = i16_at(data, p).max(0) as usize;
        let color = [data[p + 2], data[p + 3], data[p + 4]];
        p += 6;
        let mut raw_values = Vec::with_capacity(n);
        for k in 0..n {
            if p + k * 2 + 2 > data.len() {
                break;
            }
            raw_values.push(i16_at(data, p + k * 2) as u16);
        }
        p += n * 2;
        out.push(crate::lmcars_body::ColorGroup {
            color,
            indices: raw_values.iter().map(|b| b & 0x7FFF).collect(),
            lit: raw_values
                .iter()
                .filter(|b| *b & 0x8000 != 0)
                .map(|b| b & 0x7FFF)
                .collect(),
            raw_values,
        });
    }
    out
}

/// The `g` records (`c50`) of a mesh: `R,G,B,index` (4 B), which `FUN_0045f780` (`0x45f780`) puts
/// in the palette every frame.
pub fn c50_records(data: &[u8], fields: &MeshFields) -> Vec<PaletteRecord> {
    let Some(at) = fields.c50_at else {
        return Vec::new();
    };
    (0..fields.counts.c50.max(0) as usize)
        .map(|i| at + i * 4)
        .take_while(|o| o + 4 <= data.len())
        .map(|o| PaletteRecord {
            index: data[o + 3],
            rgb: [data[o], data[o + 1], data[o + 2]],
        })
        .collect()
}

/// The pool of normals of the track: the end of the 1st section of the `.trk` (`TRACKnn`), records
/// of 8 B (3 unit Q12 `i16` + 1 zero `i16`).
pub fn track_normal(t: &TrkFile) -> Vec<[i16; 3]> {
    let b = t.bytes();
    let Some(s) = t.sections.first() else {
        return Vec::new();
    };
    let (start, end) = (s.data_offset, s.data_end.min(b.len()));
    let unit = |o: usize| {
        let r = |k: usize| i16_at(b, o + k) as i32;
        let (x, y, z) = (r(0), r(2), r(4));
        r(6) == 0 && (((x * x + y * y + z * z) as f64).sqrt() - 4096.0).abs() <= 8.0
    };
    let Some(mut o) = end.checked_sub(4) else {
        return Vec::new();
    };
    let pool_end = o;
    while o >= start + 12 && unit(o - 8) {
        o -= 8;
    }
    (o..pool_end)
        .step_by(8)
        .map(|a| [i16_at(b, a), i16_at(b, a + 2), i16_at(b, a + 4)])
        .collect()
}

/// The largest palette position the mesh refers to: the largest colour index of its face vertices,
/// plus 1.
pub fn palette_entries_needed(mesh: &CellMesh) -> usize {
    mesh.face_vertices
        .iter()
        .map(|v| v.color_index as usize + 1)
        .max()
        .unwrap_or(0)
}

//
// The sub-fields of the face
//

/// The proven sub-fields of a face record (`0x1C`), from the raw `u32` at `+0xC`, `+0x10`, `+0x14`,
/// `+0x18`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceFields {
    /// The raw `u32` at `+0xC`.
    pub at_0xc: u32,
    /// The raw `u32` at `+0x10` (index of the object list).
    pub at_0x10: u32,
    /// The raw `u32` at `+0x14` (not identified; `FUN_0044fa50` does not read it).
    pub at_0x14: u32,
    /// The raw `u32` at `+0x18` (bit `31` = the face is drawn).
    pub at_0x18: u32,
}

impl FaceFields {
    /// The material code: byte `+0x0D`, bits `0..4` (the engine indexes `DAT_004a7900` with it).
    pub fn code_material(&self) -> u8 {
        ((self.at_0xc >> 8) & 0xFF) as u8 & 0x1F
    }

    /// Bit `0x20` of byte `+0x0D` = switches the texture wrap on.
    pub fn wrap(&self) -> bool {
        ((self.at_0xc >> 8) & 0x20) != 0
    }

    /// Bit `0x80` of byte `+0x0D` = no back-face culling for this face (`DrawTrackTile`,
    /// `0x461900`).
    pub fn nocull(&self) -> bool {
        ((self.at_0xc >> 8) & 0x80) != 0
    }

    /// The `u32` at `+0x10`, the index the constructor converts into a pointer.
    pub fn index(&self) -> u32 {
        self.at_0x10
    }
}

/// Extracts the sub-fields of a face already read (`crate::trk::MeshFace::extra`).
pub fn face_fields(face: &MeshFace) -> FaceFields {
    FaceFields {
        at_0xc: face.extra[0] as u32,
        at_0x10: face.extra[1] as u32,
        at_0x14: face.extra[2] as u32,
        at_0x18: face.extra[3] as u32,
    }
}

//
// The light records
//

/// Measures of the contents of a light block (`0x1800` B).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightStats {
    /// Size of the block (expected: [`LIGHT_BLOCK_SIZE`]).
    pub len: usize,
    /// How many bytes are zero.
    pub zeros: usize,
    /// How many distinct byte values (0..256).
    pub distinct: usize,
    /// The smallest byte.
    pub min: u8,
    /// The largest byte.
    pub max: u8,
    /// The complete histogram (256 positions).
    pub histogram: [usize; 256],
}

impl LightStats {
    /// The share of zero bytes.
    pub fn zero_fraction(&self) -> f64 {
        if self.len == 0 {
            0.0
        } else {
            self.zeros as f64 / self.len as f64
        }
    }
}

/// Measures the contents of a light block.
pub fn light_stats(block: &[u8]) -> LightStats {
    let mut histogram = [0usize; 256];
    let mut zeros = 0usize;
    let mut min = u8::MAX;
    let mut max = 0u8;
    for &x in block {
        histogram[x as usize] += 1;
        if x == 0 {
            zeros += 1;
        }
        min = min.min(x);
        max = max.max(x);
    }
    let distinct = histogram.iter().filter(|&&c| c > 0).count();
    LightStats {
        len: block.len(),
        zeros,
        distinct,
        min: if block.is_empty() { 0 } else { min },
        max,
        histogram,
    }
}

/// The light blocks of a track, in the order of the 8 records (the absent ones stay `None`).
pub fn light_blocks(trk: &TrkFile) -> Vec<Option<Vec<u8>>> {
    (0..crate::trk::LIGHT_COUNT)
        .map(|i| trk.light_block(i).map(|b| b.to_vec()))
        .collect()
}

//
// The 4 lists of the cell
//

/// Measures of the 4 lists of the cell (the pairs of `u16`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CellListsStats {
    /// How many cells with data were seen.
    pub cells: usize,
    /// Total entries (pairs of `u16`) in the 4 lists.
    pub entries: usize,
    /// The smallest value seen.
    pub min: u16,
    /// The largest value seen.
    pub max: u16,
    /// How many entries have the 2nd value equal to the 1st (degenerate pairs).
    pub equal_pairs: usize,
}

/// Measures the 4 lists of all the cells with data of a track.
pub fn cell_lists_stats(trk: &TrkFile) -> CellListsStats {
    let mut s = CellListsStats {
        min: u16::MAX,
        ..Default::default()
    };
    for c in &trk.cells {
        if c.empty {
            continue;
        }
        s.cells += 1;
        for list in &c.lists {
            for &(a, b) in list {
                s.entries += 1;
                s.min = s.min.min(a.min(b));
                s.max = s.max.max(a.max(b));
                if a == b {
                    s.equal_pairs += 1;
                }
            }
        }
    }
    if s.entries == 0 {
        s.min = 0;
    }
    s
}

/// The difference `field − column × 0x2000` of a cell, to test the column: it must be the same for
/// all the cells of a track.
pub fn column_residual(mesh: &CellMesh, col: u32) -> i64 {
    mesh.unknown0 as i64 - col as i64 * 0x2000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_a_minimal_mesh_payload() {
        let mut b = vec![0u8; MESH_FIELD_BEFORE_COUNT];
        // n = 1
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&[0u8; 12]);
        b.extend_from_slice(&[0u8; 12]);
        // m = 1
        b.extend_from_slice(&1u32.to_le_bytes());
        // 1 face
        b.extend_from_slice(&[0u8; FACE_RECORD_LEN]);
        // k = 0
        b.extend_from_slice(&0u32.to_le_bytes());
        // F = 0
        b.extend_from_slice(&0u32.to_le_bytes());
        // V = 3
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&[0u8; 3 * FACE_VERTEX_LEN]);
        // a, b
        b.extend_from_slice(&7u32.to_le_bytes());
        b.extend_from_slice(&5u32.to_le_bytes());
        // c, d, e, ca, g = 0
        for _ in 0..5 {
            b.extend_from_slice(&0i16.to_le_bytes());
        }
        b.extend_from_slice(&[0u8; MESH_TAIL_SHORTS * 2]);

        let f = walk_mesh_at(&b, 0, b.len()).expect("should walk");
        assert_eq!(
            f.end,
            b.len(),
            "the walk must end at the end of the payload"
        );
        assert_eq!(f.counts.vertices, 1);
        assert_eq!(f.counts.faces, 1);
        assert_eq!(f.counts.face_vertices, 3);
        assert_eq!(f.counts.palette_size, 5);
        assert_eq!(f.counts.c44, 7);
    }

    #[test]
    fn palette_records_are_rgb_plus_index() {
        let data = [10u8, 20, 30, 2, 40, 50, 60, 5];
        let fields = MeshFields {
            start: 0,
            end: 0,
            counts: MeshCounts {
                palette_records: 2,
                palette_size: 6,
                ..Default::default()
            },
            palette_records_at: Some(0),
            shade_groups_at: None,
            c50_at: None,
        };
        let recs = palette_records(&data, &fields);
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].rgb, [10, 20, 30]);
        assert_eq!(recs[0].index, 2);
        assert_eq!(recs[1].index, 5);
    }

    #[test]
    fn face_subfields_come_from_the_right_bytes() {
        // +0xC: byte 0 = 0xAA, byte 1 = material code 5 | wrap 0x20 => 0x25
        let extra = [0x0000_25AAu32 as i32, 11, 22, 0x8000_0000u32 as i32];
        let f = FaceFields {
            at_0xc: extra[0] as u32,
            at_0x10: extra[1] as u32,
            at_0x14: extra[2] as u32,
            at_0x18: extra[3] as u32,
        };
        assert_eq!(f.code_material(), 5);
        assert!(f.wrap());
        assert_eq!(f.at_0x10, 11);
        assert_eq!(f.at_0x14, 22);
    }

    #[test]
    fn light_stats_counts_zeros_and_distinct() {
        let block = [0u8, 0, 1, 2, 2, 2];
        let s = light_stats(&block);
        assert_eq!(s.len, 6);
        assert_eq!(s.zeros, 2);
        assert_eq!(s.distinct, 3);
        assert_eq!(s.min, 0);
        assert_eq!(s.max, 2);
        assert_eq!(s.histogram[2], 3);
        assert!((s.zero_fraction() - 2.0 / 6.0).abs() < 1e-12);
    }
}
