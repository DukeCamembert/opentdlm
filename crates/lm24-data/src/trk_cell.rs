//! The rest of the cell of the `.trk`: the 12-byte tail of each cell, the remaining fields of the
//! triangle and the 4 lists of the grid. The figures are counts over the 14 tracks (7,742 cells,
//! 325,782 faces).

use std::collections::BTreeMap;

use crate::trk::{CellMesh, CellRecord, MeshFace, TrkFile};
use crate::trk_objects::{walk_cell, MESH_TRAILING_SUFFIX};

/// Size of the tail left at the end of each cell with a mesh (`12`).
pub const LEN_TAIL: usize = MESH_TRAILING_SUFFIX;

/// Offset of `f0` inside the 12-byte block.
pub const TAIL_F0_OFF: usize = 0x00;
/// `f1` (a multiple of 8 in all cells).
pub const TAIL_F1_OFF: usize = 0x02;
/// The serial number of the record (`= index + 2`, or `+ 3` in `track07`).
pub const SERIAL_TAIL_OFF: usize = 0x04;
/// `0` in all cells.
pub const RESERVED_TAIL_6_OFF: usize = 0x06;
/// The flag per track: `1` only in `track07`, `0` in the other 13.
pub const FLAG_TAIL_OFF: usize = 0x08;
/// `0` in all cells.
pub const RESERVED_TAIL_10_OFF: usize = 0x0A;

/// Number of lists per grid cell (`c1..c4`).
pub const COUNT_LIST: usize = 4;

// --- offsets of the TRIANGLE fields (record of 0x1C bytes) ---

/// `+0x0C`: 0 in all the faces.
pub const RESERVED_FACE_0C_OFF: usize = 0x0C;
/// `+0x14`: not identified (30 bits: the top 2 are 0).
pub const FACE_FIELD_14_OFF: usize = 0x14;
/// `+0x18`: not identified (only 16 bits are used).
pub const FACE_FIELD_18_OFF: usize = 0x18;
/// Index of [`RESERVED_FACE_0C_OFF`] inside [`MeshFace::extra`].
pub const EXTRA_RESERVED_FACE: usize = (RESERVED_FACE_0C_OFF - 0x0C) / 4;
/// Index of [`FACE_FIELD_14_OFF`] inside [`MeshFace::extra`].
pub const FACE_EXTRA_14: usize = (FACE_FIELD_14_OFF - 0x0C) / 4;
/// Index of [`FACE_FIELD_18_OFF`] inside [`MeshFace::extra`].
pub const FACE_EXTRA_18: usize = (FACE_FIELD_18_OFF - 0x0C) / 4;

/// The 12-byte tail of a cell, as it is in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tail {
    /// The 12 bytes as they are in the file.
    pub raw: [u8; LEN_TAIL],
}

impl Tail {
    /// An LE `i16` at an offset of the tail.
    pub fn i16_in(&self, off: usize) -> i16 {
        i16::from_le_bytes([self.raw[off], self.raw[off + 1]])
    }

    /// `f0` (`+0`): 7..=8191. Not identified.
    pub fn f0(&self) -> i16 {
        self.i16_in(TAIL_F0_OFF)
    }

    /// `f1` (`+2`): a multiple of 8; −16416..=32760. Not identified.
    pub fn f1(&self) -> i16 {
        self.i16_in(TAIL_F1_OFF)
    }

    /// The serial number of the record (`+4`): `index + 2` in the 13 normal tracks and `index + 3`
    /// in `track07`.
    pub fn serial(&self) -> i16 {
        self.i16_in(SERIAL_TAIL_OFF)
    }

    /// `+6`: 0 in all cells.
    pub fn reserved_6(&self) -> i16 {
        self.i16_in(RESERVED_TAIL_6_OFF)
    }

    /// The flag per track (`+8`): `1` only in `track07`. Not identified.
    pub fn flag(&self) -> i16 {
        self.i16_in(FLAG_TAIL_OFF)
    }

    /// `+10`: 0 in all cells.
    pub fn reserved_10(&self) -> i16 {
        self.i16_in(RESERVED_TAIL_10_OFF)
    }

    /// The tail read as 3 `i32`.
    pub fn how_3_i32(&self) -> [i32; 3] {
        let mut out = [0i32; 3];
        for (k, v) in out.iter_mut().enumerate() {
            let o = k * 4;
            *v = i32::from_le_bytes([
                self.raw[o],
                self.raw[o + 1],
                self.raw[o + 2],
                self.raw[o + 3],
            ]);
        }
        out
    }

    /// The hypothesis "3 `i32` truncated to `i16`": the high 16 bits of each `i32` would be the
    /// padding `0x0000`/`0xFFFF`. The real files refute it.
    pub fn hypothesis_3_i32_truncated(&self) -> bool {
        self.how_3_i32().iter().all(|v| {
            let high = (*v >> 16) as u16;
            high == 0x0000 || high == 0xFFFF
        })
    }

    /// `f1` is a multiple of 8.
    pub fn f1_multiple_8(&self) -> bool {
        self.f1() % 8 == 0
    }
}

/// The tail of a cell, if it has a mesh and the walk closes ([`MESH_TRAILING_SUFFIX`]). `None` in
/// cells without data.
pub fn tail(b: &[u8], rec: &CellRecord) -> Option<Tail> {
    let p = walk_cell(b, rec)?;
    if p.suffix != LEN_TAIL || p.end + LEN_TAIL > b.len() {
        return None;
    }
    let mut raw = [0u8; LEN_TAIL];
    raw.copy_from_slice(&b[p.end..p.end + LEN_TAIL]);
    Some(Tail { raw })
}

/// The tail of all the cells with a mesh of a `.trk`, in file order, with the true position `(line,
/// column)`.
pub fn tails(trk: &TrkFile) -> Vec<(u32, u32, Tail)> {
    let b = trk.bytes();
    trk.cell_records()
        .iter()
        .filter_map(|r| tail(b, r).map(|c| (r.row, r.col, c)))
        .collect()
}

/// The summary of the tails of a `.trk`, which the integration test measures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TailSummary {
    /// Cells with a mesh (the walk closed).
    pub cells: usize,
    /// Cells whose walk did not close at [`LEN_TAIL`].
    pub without_closing: usize,
    /// The remainders seen: remainder → number of cells.
    pub closings: BTreeMap<usize, usize>,
    /// Cells that satisfy the hypothesis of the "3 `i32` truncated to `i16`".
    pub hypothesis_3_i32: usize,
    /// Cells where `i32` #1 does not satisfy it.
    pub hypothesis_3_i32_gap: usize,
    /// Cells with `f1` a multiple of 8.
    pub f1_multiple_8: usize,
    /// Cells with `f1 == 0` (those that pass by chance).
    pub f1_zero: usize,
    /// Cells with `reserved_6 == 0`.
    pub reserved_6_zero: usize,
    /// Cells with `reserved_10 == 0`.
    pub reserved_10_zero: usize,
    /// Distribution of the flag `+8`.
    pub flags: BTreeMap<i16, usize>,
    /// Distribution of `serial − index`.
    pub serial_minus_index: BTreeMap<i32, usize>,
    /// `f0`: minimum and maximum.
    pub f0_min: i16,
    pub f0_max: i16,
    /// `f1`: minimum and maximum.
    pub f1_min: i16,
    pub f1_max: i16,
    /// Distinct values of `f0` and `f1`.
    pub f0_distinct: usize,
    pub f1_distinct: usize,
}

/// Measures the tails of a whole `.trk`.
pub fn tail_summary(trk: &TrkFile) -> TailSummary {
    let b = trk.bytes();
    let mut r = TailSummary {
        f0_min: i16::MAX,
        f0_max: i16::MIN,
        f1_min: i16::MAX,
        f1_max: i16::MIN,
        ..Default::default()
    };
    let mut f0s = std::collections::BTreeSet::new();
    let mut f1s = std::collections::BTreeSet::new();
    for (k, rec) in trk.cell_records().iter().enumerate() {
        let Some(p) = walk_cell(b, rec) else {
            continue;
        };
        *r.closings.entry(p.suffix).or_default() += 1;
        if p.suffix != LEN_TAIL {
            r.without_closing += 1;
            continue;
        }
        let Some(c) = tail(b, rec) else { continue };
        r.cells += 1;
        if c.hypothesis_3_i32_truncated() {
            r.hypothesis_3_i32 += 1;
        } else {
            r.hypothesis_3_i32_gap += 1;
        }
        if c.f1_multiple_8() {
            r.f1_multiple_8 += 1;
        }
        if c.f1() == 0 {
            r.f1_zero += 1;
        }
        if c.reserved_6() == 0 {
            r.reserved_6_zero += 1;
        }
        if c.reserved_10() == 0 {
            r.reserved_10_zero += 1;
        }
        *r.flags.entry(c.flag()).or_default() += 1;
        *r.serial_minus_index
            .entry(c.serial() as i32 - k as i32)
            .or_default() += 1;
        r.f0_min = r.f0_min.min(c.f0());
        r.f0_max = r.f0_max.max(c.f0());
        r.f1_min = r.f1_min.min(c.f1());
        r.f1_max = r.f1_max.max(c.f1());
        f0s.insert(c.f0());
        f1s.insert(c.f1());
    }
    r.f0_distinct = f0s.len();
    r.f1_distinct = f1s.len();
    r
}

/// The remaining fields of a triangle, already separated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceFields {
    /// `+0x0C`: 0 in all the faces.
    pub reserved_0c: u8,
    /// `+0x0D`: the material flags (`0x1F` = code, `0x20` = wrap, `0x80` = no culling).
    pub flags_0d: u8,
    /// `+0x0E`: the low byte of the node of the face (`u16` `+0x0E`, `CarTrackProgress`
    /// `0x47ce60`).
    pub field_0e: u8,
    /// `+0x0F`: the high byte of the node of the face (only `0`, `1` and `2`).
    pub field_0f: u8,
    /// `+0x10`: the material index (0-based).
    pub material_index: i32,
    /// `+0x14`: not identified (30 bits).
    pub field_14: i32,
    /// `+0x18`: not identified (16 bits; both bytes are always a run of 1s, see [`is_run_of_ones`]).
    pub field_18: i32,
}

impl FaceFields {
    /// Reads the fields of a face (see [`MeshFace::extra`]).
    pub fn from_face(f: &MeshFace) -> Self {
        let e = &f.extra;
        let raw0c = e[EXTRA_RESERVED_FACE] as u32;
        Self {
            reserved_0c: raw0c as u8,
            flags_0d: (raw0c >> 8) as u8,
            field_0e: (raw0c >> 16) as u8,
            field_0f: (raw0c >> 24) as u8,
            material_index: e[1],
            field_14: e[FACE_EXTRA_14],
            field_18: e[FACE_EXTRA_18],
        }
    }

    /// The separated flags: (code `0..=0x1F`, `wrap`, no culling).
    pub fn flags(&self) -> (u8, bool, bool) {
        (
            self.flags_0d & 0x1F,
            self.flags_0d & 0x20 != 0,
            self.flags_0d & 0x80 != 0,
        )
    }
}

/// Does `+0x18` only use 16 bits?
pub fn field_18_and_u16(c: &FaceFields) -> bool {
    (c.field_18 as u32) >> 16 == 0
}

/// Does `+0x14` only use 30 bits?
pub fn field_14_is_30_bits(c: &FaceFields) -> bool {
    (c.field_14 as u32) >> 30 == 0
}

/// Is the value `(2^n − 1) · 2^k`, a contiguous run of bits at 1 (e.g. `0x01`, `0x02`, `0x06`,
/// `0x1F`)?
pub fn is_run_of_ones(v: u8) -> bool {
    if v == 0 {
        return true;
    }
    let v = v as u32;
    let n = v >> v.trailing_zeros();
    (n & (n + 1)) == 0
}

/// The summary of the triangle fields of a `.trk`, which the test measures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldSummary {
    /// Faces measured.
    pub faces: usize,
    /// `+0x0C` → number of faces.
    pub reserved_0c: BTreeMap<u8, usize>,
    /// `+0x0D` → number of faces.
    pub flags_0d: BTreeMap<u8, usize>,
    /// `+0x0E` → number of faces.
    pub field_0e: BTreeMap<u8, usize>,
    /// `+0x0F` → number of faces.
    pub field_0f: BTreeMap<u8, usize>,
    /// How many distinct `+0x0E` are used (at most 256).
    pub field_0e_distinct: usize,
    /// Faces with the top 2 bits of `+0x14` at 0.
    pub field_14_30_bits: usize,
    /// Faces with the top 16 bits of `+0x18` at 0.
    pub field_18_u16: usize,
    /// Faces whose low byte of `+0x18` is a run of 1s.
    pub field_18_lo8_race: usize,
    /// Faces whose high byte of `+0x18` is also a run of 1s.
    pub field_18_hi8_race: usize,
    /// `+0x14`: minimum and maximum.
    pub field_14_min: i32,
    pub field_14_max: i32,
    /// `+0x18`: minimum and maximum.
    pub field_18_min: i32,
    pub field_18_max: i32,
    /// Faces by the rounded `n.y` of the plane (which tells ground from wall).
    pub by_normal_y: BTreeMap<i16, usize>,
}

/// Measures the triangle fields of a whole `.trk`.
pub fn field_summary(trk: &TrkFile) -> FieldSummary {
    let mut r = FieldSummary {
        field_14_min: i32::MAX,
        field_14_max: i32::MIN,
        field_18_min: i32::MAX,
        field_18_max: i32::MIN,
        ..Default::default()
    };
    for mesh in trk.cell_meshes() {
        for f in &mesh.faces {
            r.faces += 1;
            let c = FaceFields::from_face(f);
            *r.reserved_0c.entry(c.reserved_0c).or_default() += 1;
            *r.flags_0d.entry(c.flags_0d).or_default() += 1;
            *r.field_0e.entry(c.field_0e).or_default() += 1;
            *r.field_0f.entry(c.field_0f).or_default() += 1;
            if field_14_is_30_bits(&c) {
                r.field_14_30_bits += 1;
            }
            if field_18_and_u16(&c) {
                r.field_18_u16 += 1;
            }
            if is_run_of_ones(c.field_18 as u32 as u8) {
                r.field_18_lo8_race += 1;
            }
            if is_run_of_ones((c.field_18 as u32 >> 8) as u8) {
                r.field_18_hi8_race += 1;
            }
            r.field_14_min = r.field_14_min.min(c.field_14);
            r.field_14_max = r.field_14_max.max(c.field_14);
            r.field_18_min = r.field_18_min.min(c.field_18);
            r.field_18_max = r.field_18_max.max(c.field_18);
            let ny = f.plane[1];
            *r.by_normal_y.entry(ny).or_default() += 1;
        }
    }
    r.field_0e_distinct = r.field_0e.len();
    r
}

/// The meshes of a `.trk` indexed by the grid cell index (`line × m + column`): the link between
/// the lists and the meshes.
pub fn meshes_per_index(trk: &TrkFile) -> BTreeMap<usize, CellMesh> {
    let b = trk.bytes();
    let m = trk.dims.1;
    trk.cell_records()
        .iter()
        .filter_map(|r| r.mesh(b).map(|mesh| ((r.row * m + r.col) as usize, mesh)))
        .collect()
}

/// The summary of the 4 lists of the grid of a `.trk`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListSummary {
    /// Total entries (the sum of the 4 lists of all cells).
    pub inputs: usize,
    /// Entries per list (`c1`, `c2`, `c3`, `c4`).
    pub by_list: [usize; COUNT_LIST],
    /// Cells with at least one entry.
    pub cells_with_list: usize,
    /// The smallest and the largest `u16` seen in the lists.
    pub gama_min: u16,
    pub gama_max: u16,
}

/// Measures the 4 lists of a whole `.trk`.
pub fn list_summary(trk: &TrkFile) -> ListSummary {
    let mut r = ListSummary {
        gama_min: u16::MAX,
        gama_max: u16::MIN,
        ..Default::default()
    };
    for c in &trk.cells {
        let n: usize = c.lists.iter().map(|l| l.len()).sum();
        if n > 0 {
            r.cells_with_list += 1;
        }
        for (k, l) in c.lists.iter().enumerate() {
            r.by_list[k] += l.len();
            r.inputs += l.len();
            for &(a, b) in l {
                r.gama_min = r.gama_min.min(a).min(b);
                r.gama_max = r.gama_max.max(a).max(b);
            }
        }
    }
    r
}

/// The sanity test of the 4 lists: whether the pair really is `(face index, material id)` or it is
/// chance, with a shifted control.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Identity {
    /// All the entries of the lists (the denominator).
    pub pairs: usize,
    /// Pairs whose 1st `u16` falls within the number of faces of the cell.
    pub first_inside: usize,
    /// Of those, the ones whose 2nd `u16` is the material of the face pointed to.
    pub identity: usize,
    /// The control: the 1st one shifted `+1` (and the 2nd the same).
    pub pair_control: usize,
    pub identity_control: usize,
    /// Pairs whose 2nd `u16` fits in the number of materials of the track.
    pub second_fits: usize,
}

impl Identity {
    /// The rate of the identity (`0.0` if there are no pairs).
    pub fn rate(&self) -> f64 {
        self.identity as f64 / self.first_inside.max(1) as f64
    }

    /// The rate of the control (the 1st one shifted `+1`).
    pub fn control_rate(&self) -> f64 {
        self.identity_control as f64 / self.pair_control.max(1) as f64
    }

    /// The rate at which the 1st `u16` falls within the number of faces of its own cell.
    pub fn first_rate_inside(&self) -> f64 {
        self.first_inside as f64 / self.pairs.max(1) as f64
    }
}

/// Runs the sanity test of the 4 lists against the faces of the same cells (and the shifted
/// control).
pub fn list_identity_vs_faces(trk: &TrkFile) -> Identity {
    let meshes = meshes_per_index(trk);
    let materials = trk.materials().len();
    let mut r = Identity::default();
    for c in &trk.cells {
        let Some(mesh) = meshes.get(&c.index) else {
            continue;
        };
        let nf = mesh.faces.len();
        for l in &c.lists {
            for &(a, b) in l {
                r.pairs += 1;
                let a = a as usize;
                if a < nf {
                    r.first_inside += 1;
                    if mesh.faces[a].extra[1] == b as i32 {
                        r.identity += 1;
                    }
                    if (b as usize) < materials {
                        r.second_fits += 1;
                    }
                }
                if a + 1 < nf {
                    r.pair_control += 1;
                    if mesh.faces[a + 1].extra[1] == b as i32 {
                        r.identity_control += 1;
                    }
                }
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trk::CellRecord;

    fn u32v(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    fn tail_of(f0: i16, f1: i16, serial: i16, flag: i16) -> Tail {
        let mut b = [0u8; LEN_TAIL];
        b[TAIL_F0_OFF..TAIL_F0_OFF + 2].copy_from_slice(&f0.to_le_bytes());
        b[TAIL_F1_OFF..TAIL_F1_OFF + 2].copy_from_slice(&f1.to_le_bytes());
        b[SERIAL_TAIL_OFF..SERIAL_TAIL_OFF + 2].copy_from_slice(&serial.to_le_bytes());
        b[FLAG_TAIL_OFF..FLAG_TAIL_OFF + 2].copy_from_slice(&flag.to_le_bytes());
        Tail { raw: b }
    }

    #[test]
    fn tail_reads_six_i16_in_right_places() {
        let c = tail_of(0x1FFF, 6392, 31, 0);
        assert_eq!(c.f0(), 0x1FFF);
        assert_eq!(c.f1(), 6392);
        assert_eq!(c.serial(), 31);
        assert_eq!(c.reserved_6(), 0);
        assert_eq!(c.flag(), 0);
        assert_eq!(c.reserved_10(), 0);
        assert!(c.f1_multiple_8());
        assert!(
            !c.hypothesis_3_i32_truncated(),
            "f1 = 6392 is not padding: the hypothesis cannot match the real case"
        );
    }

    #[test]
    fn three_i32_hypothesis_does_not_match_in_real_case() {
        let real = tail_of(0x1FFF, 6392, 31, 0);
        assert_eq!(real.how_3_i32(), [0x18F8_1FFF, 31, 0]);
        assert!(
            !real.hypothesis_3_i32_truncated(),
            "the real case cannot satisfy the hypothesis (f1 != padding)"
        );
        assert!(tail_of(0x1FFF, 0, 31, 0).hypothesis_3_i32_truncated());
        assert!(tail_of(0x1FFF, -1, 31, 0).hypothesis_3_i32_truncated());
    }

    #[test]
    fn tail_exits_from_synthetic_cell_in_closing_place() {
        let mut b: Vec<u8> = Vec::new();
        b.extend_from_slice(&u32v(0x1000));
        b.extend_from_slice(&u32v(1));
        for k in 0..3 {
            b.extend_from_slice(&u32v(100 + k));
        }
        for _ in 0..6 {
            b.extend_from_slice(&0i16.to_le_bytes());
        }
        b.extend_from_slice(&u32v(0));
        b.extend_from_slice(&u32v(0));
        b.extend_from_slice(&u32v(0)); // c47 = 0
        b.extend_from_slice(&u32v(0));
        b.extend_from_slice(&u32v(0)); // a
        b.extend_from_slice(&u32v(0)); // b
        for _ in 0..5 {
            b.extend_from_slice(&0i16.to_le_bytes());
        }
        for _ in 0..15 {
            b.extend_from_slice(&0i16.to_le_bytes());
        }
        b.extend_from_slice(&0x1FFFi16.to_le_bytes());
        b.extend_from_slice(&8i16.to_le_bytes());
        b.extend_from_slice(&5i16.to_le_bytes());
        b.extend_from_slice(&0i16.to_le_bytes());
        b.extend_from_slice(&1i16.to_le_bytes());
        b.extend_from_slice(&0i16.to_le_bytes());
        let end = b.len();
        let rec = CellRecord {
            offset: 0,
            name: "Z0-X0-T".into(),
            col: 0,
            row: 0,
            payload: 0..end,
            regions: None,
        };
        let c = tail(&b, &rec).expect("it should read the tail");
        assert_eq!(c.f0(), 0x1FFF);
        assert_eq!(c.f1(), 8);
        assert_eq!(c.serial(), 5);
        assert_eq!(c.flag(), 1);
        assert!(
            !c.hypothesis_3_i32_truncated(),
            "f1 = 8 is not padding: the hypothesis cannot match"
        );
    }

    #[test]
    fn list_identity_can_not_give_hundred_per_hundred() {
        let meshes: BTreeMap<usize, CellMesh> = BTreeMap::new();
        let _ = meshes;
        let i = Identity {
            pairs: 74_965,
            first_inside: 69_616,
            identity: 623,
            pair_control: 67_874,
            identity_control: 618,
            second_fits: 69_153,
        };
        assert!(
            i.rate() < 0.05,
            "the identity cannot get close to 100 %"
        );
        assert!((i.rate() - i.control_rate()).abs() < 0.01);
    }

    #[test]
    fn face_fields_exit_from_right_bytes() {
        let raw0c: u32 = 0x02_40_08_00; // +0x0C=0, +0x0D=8, +0x0E=0x40, +0x0F=2
        let f = MeshFace {
            first: 0,
            plane: [0, 4096, 0, 100],
            extra: [raw0c as i32, 7, 1_073_741_823, 257],
        };
        let c = FaceFields::from_face(&f);
        assert_eq!(c.reserved_0c, 0);
        assert_eq!(c.flags_0d, 8);
        assert_eq!(c.field_0e, 0x40);
        assert_eq!(c.field_0f, 2);
        assert_eq!(c.material_index, 7);
        assert_eq!(c.field_14, 1_073_741_823);
        assert_eq!(c.field_18, 257);
        assert_eq!(c.flags(), (8, false, false));
        assert!(field_14_is_30_bits(&c));
        assert!(field_18_and_u16(&c));
    }

    #[test]
    fn material_flags_exit_from_right_bits() {
        assert_eq!(
            FaceFields {
                flags_0d: 0x21,
                ..FaceFields::from_face(&MeshFace {
                    first: 0,
                    plane: [0; 4],
                    extra: [0; 4],
                })
            }
            .flags(),
            (0x01, true, false)
        );
        assert_eq!(
            FaceFields {
                flags_0d: 0x80,
                ..FaceFields::from_face(&MeshFace {
                    first: 0,
                    plane: [0; 4],
                    extra: [0; 4],
                })
            }
            .flags(),
            (0, false, true)
        );
    }

    #[test]
    fn the_1s_race_and_that_says_be() {
        for v in [
            0x01u8, 0x02, 0x03, 0x04, 0x06, 0x07, 0x08, 0x0F, 0x1F, 0x3C, 0x7F, 0xC0, 0xF0, 0xFF,
        ] {
            assert!(is_run_of_ones(v), "{v:#04X} should be a run of 1s");
        }
        for v in [0x05u8, 0x09, 0x11, 0x33, 0xAA, 0xF1] {
            assert!(!is_run_of_ones(v), "{v:#04X} should not be a run of 1s");
        }
    }
}
