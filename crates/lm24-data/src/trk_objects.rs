//! The objects of the `.trk` cells: the list of `0x24` (36) byte records between the triangles and
//! the face vertices.
//!
//! They are the panels at the side of the track (signs, barriers, trees): position, width, height,
//! UV rectangle and material index. `FUN_00457810` draws them; see [`crate::edge_objects`].

use crate::trk::{CellRecord, RecordMaterial, MeshFace, TrkFile};

/// Size of a record of the object list: `0x24` = 36 bytes.
pub const OBJECT_RECORD_LEN: usize = 0x24;

/// Offset, in the triangle record, of the material index (the field `FUN_0044fa50` uses as a
/// pointer to the material).
pub const FACE_INDEX_MATERIAL_OFF: usize = 0x10;

/// Index of the field [`FACE_INDEX_MATERIAL_OFF`] inside `MeshFace::extra`.
pub const FACE_EXTRA_INDEX_MATERIAL: usize = (FACE_INDEX_MATERIAL_OFF - 0x0C) / 4;

// --- fields of the 0x24-byte OBJECT (from the drawing code FUN_00457810) ---

/// `+0x00` `i16`: the x coordinate of the panel (1/4096, relative to the cell).
pub const OBJ_POS_X_OFF: usize = 0x00;
/// `+0x02` `i16`: the y coordinate (height) of the panel.
pub const OBJ_POS_Y_OFF: usize = 0x02;
/// `+0x04` `i16`: the z coordinate of the panel.
pub const OBJ_POS_Z_OFF: usize = 0x04;
/// `+0x06` `i16`: the width of the panel.
pub const OBJ_WIDTH_OFF: usize = 0x06;
/// `+0x08` `i16`: the height of the panel (added to `+0x02`).
pub const OBJ_HEIGHT_OFF: usize = 0x08;
/// `+0x0A`: 6 bytes nobody reads.
pub const OBJ_UNKNOWN_OFF: usize = 0x0A;
/// `+0x10` `f32`: u0 of the UV rectangle.
pub const OBJ_UV_U0_OFF: usize = 0x10;
/// `+0x14` `f32`: v0 of the UV rectangle.
pub const OBJ_UV_V0_OFF: usize = 0x14;
/// `+0x18` `f32`: u1 of the UV rectangle.
pub const OBJ_UV_U1_OFF: usize = 0x18;
/// `+0x1C` `f32`: v1 of the UV rectangle.
pub const OBJ_UV_V1_OFF: usize = 0x1C;
/// `+0x20` `u32`: the MATERIAL index (the engine replaces it by a pointer).
pub const OBJ_INDEX_MATERIAL_OFF: usize = 0x20;

/// The suffix the cell branch reads after the mesh: the walk of [`walk_cell`] always ends 12 bytes
/// before the end of the record.
pub const MESH_TRAILING_SUFFIX: usize = 12;

/// An object: the raw `0x24` bytes of a record of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Object {
    /// The `0x24` bytes as they are in the file.
    pub raw: [u8; OBJECT_RECORD_LEN],
}

impl Object {
    fn i16_in(&self, off: usize) -> i16 {
        i16::from_le_bytes([self.raw[off], self.raw[off + 1]])
    }

    fn f32_in(&self, off: usize) -> f32 {
        f32::from_le_bytes(self.raw[off..off + 4].try_into().expect("4 bytes"))
    }

    /// The position of the panel, in 1/4096 and relative to the cell (`x`, `y` = height, `z`).
    pub fn position(&self) -> [i16; 3] {
        [
            self.i16_in(OBJ_POS_X_OFF),
            self.i16_in(OBJ_POS_Y_OFF),
            self.i16_in(OBJ_POS_Z_OFF),
        ]
    }

    /// The width of the panel (`+0x06`).
    pub fn width(&self) -> i16 {
        self.i16_in(OBJ_WIDTH_OFF)
    }

    /// The height of the panel (`+0x08`).
    pub fn height(&self) -> i16 {
        self.i16_in(OBJ_HEIGHT_OFF)
    }

    /// The UV rectangle `[u0, v0, u1, v1]` (`+0x10`, `+0x14`, `+0x18`, `+0x1C`).
    pub fn uv(&self) -> [f32; 4] {
        [
            self.f32_in(OBJ_UV_U0_OFF),
            self.f32_in(OBJ_UV_V0_OFF),
            self.f32_in(OBJ_UV_U1_OFF),
            self.f32_in(OBJ_UV_V1_OFF),
        ]
    }

    /// The 6 bytes at `+0x0A..+0x0F` (nobody reads them; see [`OBJ_UNKNOWN_OFF`]).
    pub fn unknown_bytes(&self) -> [u8; 6] {
        self.raw[OBJ_UNKNOWN_OFF..OBJ_UNKNOWN_OFF + 6]
            .try_into()
            .expect("6 bytes")
    }

    /// The material index (`+0x20`): the engine replaces it by a pointer to `materials[idx]`.
    pub fn material_index(&self) -> i32 {
        i32::from_le_bytes(
            self.raw[OBJ_INDEX_MATERIAL_OFF..OBJ_INDEX_MATERIAL_OFF + 4]
                .try_into()
                .expect("4 bytes"),
        )
    }
}

/// The result of walking the mesh data of a cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Walked {
    /// Where the mesh starts (the field before the vertex count).
    pub start: usize,
    /// Where the object list starts (right after the triangles).
    pub start_objects: usize,
    /// `k` (the number of objects) as read.
    pub k: i64,
    /// The objects read.
    pub objects: Vec<Object>,
    /// Where the walk ended.
    pub end: usize,
    /// How many bytes were left to the end of the record ([`MESH_TRAILING_SUFFIX`] in the cells
    /// that close).
    pub suffix: usize,
}

impl Walked {
    /// The number of objects.
    pub fn n_objects(&self) -> usize {
        self.objects.len()
    }
}

/// A byte reader with limits.
struct Reader<'a> {
    b: &'a [u8],
    p: usize,
    limit: usize,
}

impl<'a> Reader<'a> {
    fn fit(&self, n: usize) -> bool {
        self.p.checked_add(n).is_some_and(|e| e <= self.limit)
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        self.fit(n).then(|| {
            self.p += n;
        })
    }

    fn u32(&mut self) -> Option<u32> {
        if !self.fit(4) {
            return None;
        }
        let v = u32::from_le_bytes(self.b[self.p..self.p + 4].try_into().ok()?);
        self.p += 4;
        Some(v)
    }

    fn i16(&mut self) -> Option<i16> {
        if !self.fit(2) {
            return None;
        }
        let v = i16::from_le_bytes([self.b[self.p], self.b[self.p + 1]]);
        self.p += 2;
        Some(v)
    }

    /// Skips `n × size` bytes (checking for overflow).
    fn skip_records(&mut self, n: i64, size: usize) -> Option<()> {
        if n <= 0 {
            return Some(());
        }
        let total = (n as usize).checked_mul(size)?;
        self.skip(total)
    }
}

/// Walks the mesh of a cell from the field before the count (`rec.payload.start`), returning the
/// objects and where the walk ended.
pub fn walk_cell(b: &[u8], rec: &CellRecord) -> Option<Walked> {
    let start = rec.payload.start;
    let record_end = rec.payload.end.min(b.len());
    let mut c = Reader {
        b,
        p: start,
        limit: record_end,
    };

    // +0: the world coordinate of the column; +4: the vertex count.
    c.u32()?;
    let n = (c.u32()? as u16) as i16;
    if n == 0 {
        return Some(Walked {
            start,
            start_objects: c.p,
            k: 0,
            objects: Vec::new(),
            end: c.p,
            suffix: record_end.saturating_sub(c.p),
        });
    }
    if n > 0 {
        c.skip_records(n as i64, 12)?;
    }
    c.skip(12)?;

    let m = (c.u32()? as u16) as i16;
    if m > 0 {
        c.skip_records(m as i64, 0x1C)?;
    }

    let start_objects = c.p;
    let k = (c.u32()? as u16) as i16;
    let mut objects = Vec::new();
    if k > 0 {
        objects.reserve(k as usize);
        for _ in 0..k {
            let o = c.p;
            let mut raw = [0u8; OBJECT_RECORD_LEN];
            raw.copy_from_slice(b.get(o..o + OBJECT_RECORD_LEN)?);
            c.p += OBJECT_RECORD_LEN;
            objects.push(Object { raw });
        }
    }

    // The rest of the layout.
    let c47 = (c.u32()? & 0xFF) as u8;
    if c47 != 0 {
        c.skip_records(c47 as i64, 8)?;
    }
    let v = (c.u32()? as u16) as i16;
    if v > 0 {
        c.skip_records(v as i64, 0x14)?;
    }
    c.u32()?; // a
    c.u32()?; // b
    let c52 = c.i16()?;
    if c52 != 0 {
        for _ in 0..c52.max(0) as usize {
            let n2 = c.i16()?;
            c.skip(4)?;
            if n2 > 0 {
                c.skip_records(n2 as i64, 2)?;
            }
        }
    }
    let c4c = c.i16()?;
    if c4c != 0 {
        c.skip_records(c4c as i64, 2)?;
    }
    let c4e = c.i16()?;
    if c4e != 0 {
        if c4c == 0 {
            c.skip_records(c4e as i64, 2)?;
        } else if c4e > 0 {
            c.skip_records(c4e as i64, 1)?;
        }
    }
    let ca = c.i16()?;
    if ca != 0 {
        c.skip_records(ca as i64, 4)?;
    }
    let c50 = c.i16()?;
    if c50 != 0 {
        c.skip_records(c50 as i64, 4)?;
    }
    c.skip(15 * 2)?;

    Some(Walked {
        start,
        start_objects,
        k: k as i64,
        objects,
        end: c.p,
        suffix: record_end.saturating_sub(c.p),
    })
}

/// The material selected by the index of a face (`trk::MeshFace::extra[1]`) or by `+0x20` of an
/// object.
pub fn index_material(idx: i32, materials: &[RecordMaterial]) -> Option<&RecordMaterial> {
    if idx < 0 {
        return None;
    }
    materials.get(idx as usize)
}

/// The material index of a triangle (`+0x10`).
pub fn face_material_index(f: &MeshFace) -> i32 {
    f.extra[FACE_EXTRA_INDEX_MATERIAL]
}

/// An aggregate summary of a `.trk`, for the tests and the example.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    /// Cells whose walk was completed.
    pub cells: usize,
    /// Cells whose walk did not even start (no data).
    pub empty_cells: usize,
    /// Objects read (the sum of the `k`).
    pub objects: usize,
    /// The distinct `k` seen: `k` → number of cells.
    pub k_distinct: Vec<(i64, usize)>,
    /// The remainders (`suffix`) seen: remainder → number of cells.
    pub suffixes: Vec<(usize, usize)>,
    /// Number of cells whose remainder is not [`MESH_TRAILING_SUFFIX`].
    pub without_closing: usize,
    /// Distinct objects by contents (in the whole file).
    pub distinct_objects: usize,
    /// The largest material index used by the faces.
    pub max_face_index: i32,
    /// How many faces use an index outside the material table.
    pub faces_outside_table: usize,
    /// How many distinct materials the faces use.
    pub face_materials: usize,
    /// The largest `+0x20` used by the objects.
    pub max_object_index: i32,
    /// How many objects use a `+0x20` outside the material table.
    pub objects_outside_table: usize,
    /// How many distinct materials the objects use.
    pub object_materials: usize,
    /// The position `+(0x00, 0x02, 0x04)`: minimum and maximum per axis.
    pub pos_min: [i16; 3],
    /// Maximum of the position per axis.
    pub pos_max: [i16; 3],
    /// Minimum of the width (`+0x06`).
    pub min_width: i16,
    /// Maximum of the width.
    pub max_width: i16,
    /// Minimum of the height (`+0x08`).
    pub min_height: i16,
    /// Maximum of the height.
    pub max_height: i16,
    /// The UVs (`+0x10..+0x1C`): minimum of the first 2 and maximum of the last 2.
    pub uv_min: f32,
    /// The maximum of the end UVs (`u1`, `v1`).
    pub uv_max: f32,
    /// How many objects have UVs outside `[0,1]`.
    pub objects_uv_outside: usize,
    /// How many objects have `u1 < u0` or `v1 < v0` (inverted rectangle).
    pub objects_uv_inverted: usize,
    /// The distinct patterns of `+0x0A..+0x0F` (6 bytes nobody reads): pattern → number of objects.
    pub patterns_0a: Vec<([u8; 6], usize)>,
    /// How many objects have their height (`+0x02`) outside the `y` range of the box of their cell.
    /// Informative only.
    pub objects_y_outside_box: usize,
}

fn count<T: Ord>(v: &mut Vec<(T, usize)>, x: T) {
    match v.binary_search_by(|(k, _)| k.cmp(&x)) {
        Ok(i) => v[i].1 += 1,
        Err(i) => v.insert(i, (x, 1)),
    }
}

/// Measures a whole `.trk` (used by the test and the example).
pub fn summary(trk: &TrkFile) -> Summary {
    let materials = trk.materials();
    let bytes = trk.bytes();
    let mut r = Summary {
        max_face_index: -1,
        max_object_index: -1,
        pos_min: [i16::MAX; 3],
        pos_max: [i16::MIN; 3],
        min_width: i16::MAX,
        max_width: i16::MIN,
        min_height: i16::MAX,
        max_height: i16::MIN,
        uv_min: f32::MAX,
        uv_max: f32::MIN,
        ..Default::default()
    };
    let mut distinct: std::collections::BTreeSet<[u8; OBJECT_RECORD_LEN]> = Default::default();
    let mut mats_face: std::collections::BTreeSet<i32> = Default::default();
    let mut mats_obj: std::collections::BTreeSet<i32> = Default::default();

    for rec in trk.cell_records() {
        let Some(p) = walk_cell(bytes, &rec) else {
            r.empty_cells += 1;
            continue;
        };
        r.cells += 1;
        count(&mut r.suffixes, p.suffix);
        if p.suffix != MESH_TRAILING_SUFFIX {
            r.without_closing += 1;
        }
        count(&mut r.k_distinct, p.k);
        r.objects += p.objects.len();

        // The mesh of the cell: its box of 6 `i16` is a check of the position of the objects.
        let mesh = rec.mesh(bytes);
        let box_ = mesh.as_ref().map(|m| m.bounds);

        for o in &p.objects {
            distinct.insert(o.raw);
            let pos = o.position();
            if let Some(bx) = box_ {
                let inside = pos[1] >= bx[2] && pos[1] <= bx[3];
                if !inside {
                    r.objects_y_outside_box += 1;
                }
            }
            for k in 0..3 {
                r.pos_min[k] = r.pos_min[k].min(pos[k]);
                r.pos_max[k] = r.pos_max[k].max(pos[k]);
            }
            r.min_width = r.min_width.min(o.width());
            r.max_width = r.max_width.max(o.width());
            r.min_height = r.min_height.min(o.height());
            r.max_height = r.max_height.max(o.height());
            let uv = o.uv();
            r.uv_min = r.uv_min.min(uv[0]).min(uv[1]).min(uv[2]).min(uv[3]);
            r.uv_max = r.uv_max.max(uv[0]).max(uv[1]).max(uv[2]).max(uv[3]);
            if uv.iter().any(|v| !(0.0..=1.0).contains(v)) {
                r.objects_uv_outside += 1;
            }
            if uv[2] < uv[0] || uv[3] < uv[1] {
                r.objects_uv_inverted += 1;
            }
            count(&mut r.patterns_0a, o.unknown_bytes());
            let idx = o.material_index();
            r.max_object_index = r.max_object_index.max(idx);
            if index_material(idx, &materials).is_none() {
                r.objects_outside_table += 1;
            } else {
                mats_obj.insert(idx);
            }
        }

        if let Some(m) = mesh.as_ref() {
            for f in &m.faces {
                let idx = face_material_index(f);
                r.max_face_index = r.max_face_index.max(idx);
                if index_material(idx, &materials).is_none() {
                    r.faces_outside_table += 1;
                } else {
                    mats_face.insert(idx);
                }
            }
        }
    }
    r.distinct_objects = distinct.len();
    r.face_materials = mats_face.len();
    r.object_materials = mats_obj.len();
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u32v(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    fn synthetic_cell() -> (Vec<u8>, CellRecord) {
        let mut b: Vec<u8> = Vec::new();
        let ini = b.len();
        b.extend_from_slice(&u32v(0x1000));
        b.extend_from_slice(&u32v(1));
        for k in 0..3 {
            b.extend_from_slice(&u32v(100 + k));
        }
        for _ in 0..6 {
            b.extend_from_slice(&0i16.to_le_bytes());
        }
        b.extend_from_slice(&u32v(1));
        for k in 0..7 {
            b.extend_from_slice(&u32v(k));
        }
        b.extend_from_slice(&u32v(2));
        let mut o1 = [0u8; OBJECT_RECORD_LEN];
        o1[OBJ_POS_X_OFF..OBJ_POS_X_OFF + 2].copy_from_slice(&100i16.to_le_bytes());
        o1[OBJ_POS_Y_OFF..OBJ_POS_Y_OFF + 2].copy_from_slice(&(-20i16).to_le_bytes());
        o1[OBJ_POS_Z_OFF..OBJ_POS_Z_OFF + 2].copy_from_slice(&300i16.to_le_bytes());
        o1[OBJ_WIDTH_OFF..OBJ_WIDTH_OFF + 2].copy_from_slice(&400i16.to_le_bytes());
        o1[OBJ_HEIGHT_OFF..OBJ_HEIGHT_OFF + 2].copy_from_slice(&800i16.to_le_bytes());
        o1[OBJ_UV_U0_OFF..OBJ_UV_U0_OFF + 4].copy_from_slice(&0.03125f32.to_le_bytes());
        o1[OBJ_UV_V0_OFF..OBJ_UV_V0_OFF + 4].copy_from_slice(&0.25f32.to_le_bytes());
        o1[OBJ_UV_U1_OFF..OBJ_UV_U1_OFF + 4].copy_from_slice(&0.96875f32.to_le_bytes());
        o1[OBJ_UV_V1_OFF..OBJ_UV_V1_OFF + 4].copy_from_slice(&0.75f32.to_le_bytes());
        o1[OBJ_INDEX_MATERIAL_OFF..OBJ_INDEX_MATERIAL_OFF + 4].copy_from_slice(&u32v(7));
        b.extend_from_slice(&o1);
        let mut o2 = o1;
        o2[OBJ_INDEX_MATERIAL_OFF..OBJ_INDEX_MATERIAL_OFF + 4].copy_from_slice(&u32v(3));
        b.extend_from_slice(&o2);
        b.extend_from_slice(&u32v(0)); // c47 = 0
        b.extend_from_slice(&u32v(1));
        b.extend_from_slice(&[0u8; 0x14]);
        b.extend_from_slice(&u32v(0)); // a
        b.extend_from_slice(&u32v(0)); // b
        for _ in 0..5 {
            b.extend_from_slice(&0i16.to_le_bytes());
        }
        for _ in 0..15 {
            b.extend_from_slice(&0i16.to_le_bytes());
        }
        let end = b.len();
        b.extend_from_slice(&[0u8; MESH_TRAILING_SUFFIX]);
        let rec = CellRecord {
            offset: 0,
            name: "Z0-X0-T".into(),
            col: 0,
            row: 0,
            payload: ini..end + MESH_TRAILING_SUFFIX,
            regions: None,
        };
        (b, rec)
    }

    #[test]
    fn a_synthetic_cell_reads_its_objects_and_closes_at_12() {
        let (b, rec) = synthetic_cell();
        let p = walk_cell(&b, &rec).expect("should walk");
        assert_eq!(p.n_objects(), 2);
        assert_eq!(p.k, 2);
        assert_eq!(p.suffix, MESH_TRAILING_SUFFIX);
        assert_eq!(p.objects[0].material_index(), 7);
        assert_eq!(p.objects[1].material_index(), 3);
        assert_eq!(p.objects[0].position(), [100, -20, 300]);
        assert_eq!(p.objects[0].width(), 400);
        assert_eq!(p.objects[0].height(), 800);
        assert_eq!(p.objects[0].uv(), [0.03125, 0.25, 0.96875, 0.75]);
        assert_eq!(p.objects[0].unknown_bytes(), [0; 6]);
    }

    #[test]
    fn the_high_byte_of_u1_is_the_old_kind_63() {
        let (b, rec) = synthetic_cell();
        let p = walk_cell(&b, &rec).unwrap();
        assert_eq!(p.objects[0].raw[OBJ_UV_U1_OFF + 3], 0x3F);
        assert!((0.5..1.0).contains(&p.objects[0].uv()[2]));
    }

    #[test]
    fn the_material_index_is_zero_based_like_the_faces() {
        let mats: Vec<RecordMaterial> = (0..3)
            .map(|i| {
                let mut raw = [0u8; 0x1C];
                raw[0x08..0x0A].copy_from_slice(&(100 + i as u16).to_le_bytes());
                RecordMaterial { raw }
            })
            .collect();
        assert_eq!(index_material(0, &mats).unwrap().texture_id(), 100);
        assert_eq!(index_material(2, &mats).unwrap().texture_id(), 102);
        assert!(index_material(3, &mats).is_none());
        assert!(index_material(-1, &mats).is_none());
    }

    #[test]
    fn a_cell_that_does_not_close_is_reported() {
        let (mut b, rec) = synthetic_cell();
        b.truncate(rec.payload.start + 8 + 12 + 12 + 4 + 0x1C + 4 + 10);
        assert!(walk_cell(&b, &rec).is_none());
    }
}
