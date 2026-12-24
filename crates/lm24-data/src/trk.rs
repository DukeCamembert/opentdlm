//! Parser of the `.trk`: the track geometry.
//!
//! The file is a list of named sections: each one is a `0x40`-byte name block followed by the mesh
//! data, closed by the sentinel `0xFFFFFFFF` and 1 flag byte (`0` ends the loop of names). After
//! the sections come the grid (`n × m` cells, `n`, `m` ≤ `0x4E`), 8 light records, the final table
//! (128 × 40 bytes) and the tail, with the regions and nodes ([`crate::trk_nodes`]) and the sound
//! samples ([`crate::engine_audio`]).

use std::fmt;
use std::path::Path;

/// Size of the name block of each section.
pub const NAME_LEN: usize = 0x40;
/// Sentinel that closes the data of each section.
pub const SENTINEL: u32 = 0xFFFF_FFFF;
/// The game's limit for the grid dimensions (`* Track too big.`).
pub const MAX_DIM: u32 = 0x4E;
/// Size of an entry of the 4 lists (two `u16`).
pub const LIST_ENTRY_SIZE: usize = 4;
/// Size of a geometry item (4 `i16`).
pub const EDGE_SIZE: usize = 8;
/// Number of `i16` of a geometry item.
pub const EDGE_SHORTS: usize = 4;
/// Size of the header of a cell record: 1 type byte (`0x01` in the grid cells) + 41.
pub const CELL_RECORD_LEN: usize = 42;
/// Number of characters of a cell name (`"Z0-X0-T"` + `NUL`).
pub const CELL_NAME_LEN: usize = 8;
/// Type byte of a cell record (instance of the grid).
pub const CELL_TYPE: u8 = 0x01;
/// Offset of the vertex count inside the mesh data, which start with a 4-byte field (the world
/// coordinate of the column).
pub const MESH_COUNT_OFFSET: usize = 4;
/// Length of a material record (`0x1C` = 28 bytes), see [`TrkFile::materials`].
pub const RECORD_MATERIAL_LEN: usize = 0x1C;
/// Number of `i16` of the box after the vertex list.
pub const MESH_BOUNDS_SHORTS: usize = 6;
/// Maximum number of vertices accepted in a mesh (sanity check).
pub const MESH_MAX_VERTICES: usize = 8192;
/// Size of a triangle (face) record.
pub const FACE_RECORD_SIZE: usize = 0x1C;
/// Size of a face vertex record.
pub const FACE_VERTEX_SIZE: usize = 0x14;
/// Size of a record of the middle list (with an index at the end).
pub const INDEX_RECORD_SIZE: usize = 0x24;
/// Maximum number of triangles per mesh (sanity check).
pub const MESH_MAX_FACES: usize = 8192;
/// Maximum number of face vertices per mesh (sanity check).
pub const MESH_MAX_FACE_VERTICES: usize = 24576;

/// Size of the data block of a light record.
pub const LIGHT_BLOCK_SIZE: usize = 0x1800;
/// Step of a light record: `i16` + block (`0x1802`).
pub const LIGHT_RECORD_SIZE: usize = 2 + LIGHT_BLOCK_SIZE;
/// Number of light records.
pub const LIGHT_COUNT: usize = 8;
/// Number of records of the final table.
pub const TABLE_RECORDS: usize = 0x80;
/// Size of a record of the final table.
pub const TABLE_RECORD_SIZE: usize = 0x28;

/// Error opening/parsing a `.trk`.
#[derive(Debug)]
pub enum TrkError {
    /// File too short.
    TooShort { len: usize },
    /// No named section was found.
    NoSections,
    /// There is no `TRACK` section (where the grid dimensions are).
    NoTrackSection,
    /// The grid dimensions were not found.
    DimsNotFound { at: usize },
    /// Dimensions outside the game's limit (`1..=0x4E`).
    BadDims { n: u32, m: u32 },
    /// The walk of the grid left the file.
    Truncated { at: usize },
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for TrkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrkError::TooShort { len } => write!(f, "file too short ({len} bytes)"),
            TrkError::NoSections => write!(f, "no named sections found"),
            TrkError::NoTrackSection => write!(f, "section 'TRACK' not found"),
            TrkError::DimsNotFound { at } => {
                write!(
                    f,
                    "grid dimensions not found (searched at {at:#X})"
                )
            }
            TrkError::BadDims { n, m } => {
                write!(f, "invalid dimensions: {n} × {m} (max. {MAX_DIM})")
            }
            TrkError::Truncated { at } => {
                write!(f, "the walk went beyond the end of the file ({at:#X})")
            }
            TrkError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl From<std::io::Error> for TrkError {
    fn from(e: std::io::Error) -> Self {
        TrkError::Io(e)
    }
}

impl std::error::Error for TrkError {}

/// A named section.
#[derive(Debug, Clone)]
pub struct Section {
    /// Name (text of the `0x40`-byte block).
    pub name: String,
    /// Offset of the name block.
    pub name_offset: usize,
    /// Offset of the start of the section data.
    pub data_offset: usize,
    /// Offset of the sentinel that closes the data (`None` for the last one, whose sentinel ends
    /// the loop of names).
    pub data_end: usize,
}

/// A grid cell.
#[derive(Debug, Clone, Default)]
pub struct Cell {
    /// Index in the grid (`line * m + column`).
    pub index: usize,
    /// Offset of the cell flag in the file.
    pub offset: usize,
    /// `true` if the flag ≠ 0 (cell without data: only the 4 bytes).
    pub empty: bool,
    /// The 5 counts (the 5th is the geometry).
    pub counts: [u8; 5],
    /// The 4 index lists (each entry is two `u16`).
    pub lists: [Vec<(u16, u16)>; 4],
    /// The geometry items (4 `i16` each).
    pub edges: Vec<[i16; EDGE_SHORTS]>,
}

/// A cell record of the `TRACK` section.
///
/// The records form a stream: each one starts with a type byte (`0x01` = grid instance), followed
/// by the name and the mesh data. The true position in the grid is the ORDER in the stream (`k /
/// m`, `k % m`), not the name: the game writes the index as one upper-cased character, so names
/// repeat for large indices.
#[derive(Debug, Clone)]
pub struct CellRecord {
    /// Offset of the type byte (the start of the record).
    pub offset: usize,
    /// The name of the record (`"Z{col}-X{row}-T"`), only faithful for indices ≤ 48. Do not use it
    /// to place the cell.
    pub name: String,
    /// Z index = the true column of the grid (`0..m`), from the order in the stream (`k % m`).
    pub col: u32,
    /// X index = the true row of the grid (`0..n`), from the order in the stream (`k / m`).
    pub row: u32,
    /// The mesh data (may be empty: the cell has no geometry).
    pub payload: std::ops::Range<usize>,
    /// The regions of the cell (`cell+0x40`): the `u32` `ReadTrackMeshRecords` reads after the
    /// mesh. After it come the id (`0x456c8f`) and the 2nd `u32` (`0x456cb3`) of the next record,
    /// so `+0x40` sits 12 bytes before what this module counts as the start of the next record.
    pub regions: Option<u32>,
}

/// The byte of the cell record that says whether it has a mesh (`1`) or is empty (`0xff`),
/// `ReadTrackMeshRecords` `0x455fa0`.
pub const CELL_FLAG_OFFSET: usize = 0x21;
/// From `cell+0x40` to the start of the next record: `+0x40` (4), and the id (4) and the 2nd `u32`
/// (4) of the header of the next record.
pub const CELL_FROM_REGIONS_NEXT: usize = 12;

impl CellRecord {
    /// The mesh of the cell, or `None` if the cell has no geometry (or the data do not close).
    pub fn mesh(&self, data: &[u8]) -> Option<CellMesh> {
        parse_cell_mesh(data, self)
    }
}

/// A triangle of the mesh (the record of `0x1C` bytes).
#[derive(Debug, Clone)]
pub struct MeshFace {
    /// Index of the 1st face vertex of this triangle (`0`, `3`, `6`, …): the other two are the next
    /// ones.
    pub first: usize,
    /// The plane equation: `n.x`, `n.y`, `n.z`, `d`, all in 12-bit fixed point, with a unit normal.
    pub plane: [i16; 4],
    /// The four `i32` at the end of the record (`+0xC`, `+0x10`, `+0x14`, `+0x18`). `extra[1]`
    /// (`+0x10`) is the material index; see [`crate::trk_fields`].
    pub extra: [i32; 4],
}

/// A face vertex (the record of `0x14` bytes): a position of the mesh, the texture coordinates and
/// a colour index.
#[derive(Debug, Clone)]
pub struct MeshFaceVertex {
    /// Index in [`CellMesh::vertices`] (the low 16 bits of the field).
    pub position: usize,
    /// Colour index (the high 16 bits of the same field), into the colour palette of the mesh
    /// (`FUN_0044fa50`).
    pub color_index: u16,
    /// The texture coordinates: `[u, v, u, v]`. The 2nd pair repeats the 1st in almost all the
    /// vertices; it belongs to the 2nd texture.
    pub uv: [f32; 4],
}

/// The mesh of a cell: its vertices, triangles and face vertices. The vertices are 3 `i32` (x, y,
/// z) in 12-bit fixed point, local to the cell.
#[derive(Debug, Clone)]
pub struct CellMesh {
    /// Offset of the record (the same as [`CellRecord::offset`]).
    pub record_offset: usize,
    /// Offset of the count field (the mesh starts 4 bytes before).
    pub start: usize,
    /// The 4-byte field before the count: the world coordinate of the cell's column, in 12-bit
    /// fixed point. It grows exactly `0x2000` per column.
    pub unknown0: i32,
    /// Number of vertices.
    pub vertex_count: usize,
    /// The vertices, in 12-bit fixed point.
    pub vertices: Vec<[i32; 3]>,
    /// The box: `min x`, `max x`, `min y`, `max y`, `min z`, `max z`.
    pub bounds: [i16; 6],
    /// The triangles (with the plane of each one).
    pub faces: Vec<MeshFace>,
    /// The face vertices (3 per triangle, in order).
    pub face_vertices: Vec<MeshFaceVertex>,
    /// How many bytes there are between the triangles and the face vertices (`8` when the middle
    /// list is empty).
    pub face_list_gap: usize,
    /// The middle list of `0x24`-byte records: the objects of the section (see [`MeshObject`]).
    pub objects: Vec<MeshObject>,
    /// The i32 before the count of the face vertices: the count of the list of 8 B records
    /// (`mesh+0x47`).
    pub field_before_face_vertices: Option<i32>,
    /// The `i32` after the face vertices: the root of the face BSP.
    pub bsp_root: Option<i32>,
}

/// An object of the section: a record of [`INDEX_RECORD_SIZE`] (`0x24`) bytes, between the
/// triangles and the face vertices. Its real layout is in [`crate::edge_objects`]; the accessors
/// marked WRONG below are an early reading.
#[derive(Debug, Clone)]
pub struct MeshObject {
    /// The raw `0x24` bytes (the layout is in `edge_objects`).
    pub raw: [u8; INDEX_RECORD_SIZE],
}

impl MeshObject {
    /// (WRONG, do not use) Reads the first 3 bytes as an RGB colour. They are the first 2 `i16` of
    /// the position.
    pub fn color(&self) -> [u8; 3] {
        [self.raw[0], self.raw[1], self.raw[2]]
    }

    /// (WRONG, do not use) Reads byte `+7` as a drawing mode. The transparency mode is byte `+0x07`
    /// of the material.
    pub fn draw_mode(&self) -> u8 {
        self.raw[7]
    }

    /// (WRONG, do not use) Reads byte `+0x1b` as a type. It is the exponent byte of the `f32` at
    /// `+0x18` (the `u1` of the UVs).
    pub fn kind(&self) -> u8 {
        self.raw[0x1b]
    }

    /// (WRONG, do not use) Reads `+0x00` as the 1st face vertex. It is the `i16` of the position
    /// (x) and the next 2 bytes (y).
    pub fn first(&self) -> i32 {
        i32::from_le_bytes([self.raw[0], self.raw[1], self.raw[2], self.raw[3]])
    }
}

impl CellMesh {
    /// A vertex in the world (`÷ 4096`).
    pub fn world_vertex(&self, i: usize) -> Option<[f32; 3]> {
        self.vertices.get(i).map(|v| {
            [
                v[0] as f32 / 4096.0,
                v[1] as f32 / 4096.0,
                v[2] as f32 / 4096.0,
            ]
        })
    }

    /// All the vertices in the world (`÷ 4096`).
    pub fn world_vertices(&self) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.vertices.iter().map(|v| {
            [
                v[0] as f32 / 4096.0,
                v[1] as f32 / 4096.0,
                v[2] as f32 / 4096.0,
            ]
        })
    }

    /// The triangles as indices into [`CellMesh::vertices`] (3 per face). Invalid faces are
    /// skipped.
    pub fn triangles(&self) -> Vec<[usize; 3]> {
        let mut out = Vec::with_capacity(self.faces.len());
        for f in &self.faces {
            let Some(vs) = self.face_vertices.get(f.first..f.first + 3) else {
                continue;
            };
            let tri = [vs[0].position, vs[1].position, vs[2].position];
            if tri.iter().all(|&p| p < self.vertices.len()) {
                out.push(tri);
            }
        }
        out
    }
}

/// The parsed `.trk`.
#[derive(Debug)]
pub struct TrkFile {
    data: Vec<u8>,
    /// Named sections, in order.
    pub sections: Vec<Section>,
    /// Grid dimensions `(n, m)`.
    pub dims: (u32, u32),
    /// Offset of the 1st byte of the grid.
    pub grid_start: usize,
    /// Offset right after the last byte of the grid (= start of the lights).
    pub grid_end: usize,
    /// Start and end of the light section.
    pub lights_start: usize,
    pub lights_end: usize,
    /// The 8 light flags (`0` = record absent).
    pub light_flags: [i16; LIGHT_COUNT],
    /// Start and end of the final table (128 × 40 bytes).
    pub table_start: usize,
    pub table_end: usize,
    /// Start of the tail (the rest of the file, which `LoadTrackData` does not read).
    pub tail_start: usize,
    /// All the cells, in order (`line * m + column`).
    pub cells: Vec<Cell>,
}

impl TrkFile {
    /// Opens and parses a `.trk` (reads the file of the installation at run time).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, TrkError> {
        let data = std::fs::read(path)?;
        Self::parse(data)
    }

    /// Parses a `.trk` already in memory.
    pub fn parse(data: Vec<u8>) -> Result<Self, TrkError> {
        let len = data.len();
        if len < NAME_LEN + 8 {
            return Err(TrkError::TooShort { len });
        }

        let sections = find_sections(&data);
        if sections.is_empty() {
            return Err(TrkError::NoSections);
        }

        // Dimensions: at the start of the data of the `TRACK` section.
        let track = sections
            .iter()
            .find(|s| s.name == "TRACK")
            .ok_or(TrkError::NoTrackSection)?;
        let (dims_off, n, m) =
            find_dims(&data, track.data_offset).ok_or(TrkError::DimsNotFound {
                at: track.data_offset,
            })?;
        let _ = dims_off;
        if n == 0 || m == 0 || n > MAX_DIM || m > MAX_DIM {
            return Err(TrkError::BadDims { n, m });
        }

        // Start of the grid: the byte after the 1st `[SENTINEL][0]` after the name of the last
        // section.
        let last = sections.last().expect("already checked that there are sections");
        let grid_start =
            find_grid_start(&data, last.name_offset + NAME_LEN).ok_or(TrkError::NoSections)?;

        // Walks the grid.
        let mut cells = Vec::with_capacity((n * m) as usize);
        let mut p = grid_start;
        for index in 0..(n * m) as usize {
            let cell = read_cell(&data, p, index)?;
            p = cell.1;
            cells.push(cell.0);
        }
        let grid_end = p;

        // 8 light records.
        let mut light_flags = [0i16; LIGHT_COUNT];
        let mut q = grid_end;
        for (i, flag) in light_flags.iter_mut().enumerate() {
            if q + 2 > len {
                return Err(TrkError::Truncated {
                    at: q + i * LIGHT_RECORD_SIZE,
                });
            }
            let v = i16::from_le_bytes([data[q], data[q + 1]]);
            *flag = v;
            q += 2;
            if v != 0 {
                q += LIGHT_BLOCK_SIZE;
                if q > len {
                    return Err(TrkError::Truncated { at: q });
                }
            }
        }
        let lights_end = q;

        // Final table.
        let table_start = lights_end;
        let table_end = table_start + TABLE_RECORDS * TABLE_RECORD_SIZE;
        if table_end > len {
            return Err(TrkError::Truncated { at: table_end });
        }

        Ok(TrkFile {
            data,
            sections,
            dims: (n, m),
            grid_start,
            grid_end,
            lights_start: grid_end,
            lights_end,
            light_flags,
            table_start,
            table_end,
            tail_start: table_end,
            cells,
        })
    }

    /// The bytes of the file.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The position of the root object of the grid `(x, y, z)` in `u`: the type 1 object before the
    /// cells (`ReadTrackMeshRecords`).
    pub fn grid_root(&self) -> Option<[i32; 3]> {
        let b = &self.data;
        let (n, m) = self.dims;
        let read = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let identity = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        let end = b.len().checked_sub(12 + 36 + 8)?;
        (0..end).find_map(|p| {
            if (0..9).all(|k| read(p + 12 + 4 * k) == identity[k])
                && read(p + 48) == n as i32
                && read(p + 52) == m as i32
            {
                Some([read(p), read(p + 4), read(p + 8)])
            } else {
                None
            }
        })
    }

    /// The position of the cell in the game frame `(x, y, z)` in `u`: the three values before
    /// `unknown0` of the mesh.
    pub fn cell_position_in_game(&self, rec: &CellRecord) -> Option<[i32; 3]> {
        let root = self.grid_root()?;
        let m = rec.mesh(&self.data)?;
        if m.start < 8 {
            return None;
        }
        let b = &self.data;
        let read = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Some([
            read(m.start - 8) + root[0],
            read(m.start - 4) + root[1],
            m.unknown0 + root[2],
        ])
    }

    /// **The minimum y of the track** (`DAT_006fb758`, in `u`): `LoadTrackData` sets it to
    /// `0x7fff` (`0x4548e3`) and `ReadTrackMeshRecords` lowers it to `local y of the record + i16
    /// [mesh+0xcc]`, with the `y` **before** adding the parent's, in two places: the record with
    /// marker **1** (the cell, `0x456aa8`/`0x456abd`) and the one with marker **4** (a mesh with a
    /// matrix, `0x45691b`/`0x456936`); the 3rd write (`0x456c89`) only stores the same value again.
    /// The cars also go through that function (`FUN_00453a10`, called at `0x422f32` after
    /// `LoadTrackData`), but `lmcars.trk` only has records with marker 2. None of the 14 tracks nor
    /// `lmcars.trk` has records with marker 4, so only the cells count. The `+0xcc` of the track
    /// mesh is the 3rd `i16` of the box that `FUN_00453ac0` reads into `+0xc8..+0xd2`:
    /// [`CellMesh::bounds`]`[2]`, the `min y`. `CarDynamics` flags the recovery when `car y >> 6 <
    /// this − 0x2e4` (`0x4745cf`).
    pub fn track_min_y(&self) -> i32 {
        let b = &self.data;
        let read = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        self.cell_records()
            .iter()
            .filter_map(|c| c.mesh(b))
            .filter(|m| m.start >= 4)
            .map(|m| read(m.start - 4) + i32::from(m.bounds[2]))
            .fold(0x7fff, i32::min)
    }

    /// The cell `(line, column)`.
    pub fn cell(&self, row: u32, col: u32) -> Option<&Cell> {
        let (_, m) = self.dims;
        if row >= self.dims.0 || col >= m {
            return None;
        }
        self.cells.get((row * m + col) as usize)
    }

    /// Cells with data (those that have counts/lists).
    pub fn data_cells(&self) -> usize {
        self.cells.iter().filter(|c| !c.empty).count()
    }

    /// Total of geometry items (the seams).
    pub fn edge_count(&self) -> usize {
        self.cells.iter().map(|c| c.edges.len()).sum()
    }

    /// The tail of the file (what `LoadTrackData` does not read).
    pub fn tail(&self) -> &[u8] {
        &self.data[self.tail_start..]
    }

    /// The data of a light record (`None` if absent).
    pub fn light_block(&self, i: usize) -> Option<&[u8]> {
        if i >= LIGHT_COUNT || self.light_flags[i] == 0 {
            return None;
        }
        let mut at = self.lights_start;
        for k in 0..i {
            at += 2;
            if self.light_flags[k] != 0 {
                at += LIGHT_BLOCK_SIZE;
            }
        }
        at += 2;
        Some(&self.data[at..at + LIGHT_BLOCK_SIZE])
    }

    /// The cell records of the `TRACK` section, in file order: `n × m`, one per grid cell.
    pub fn cell_records(&self) -> Vec<CellRecord> {
        let Some(track) = self.sections.iter().find(|s| s.name == "TRACK") else {
            return Vec::new();
        };
        scan_cell_records(&self.data, track.data_offset, track.data_end, self.dims.1)
    }

    /// The meshes of the cells that have geometry.
    pub fn cell_meshes(&self) -> Vec<CellMesh> {
        self.cell_records()
            .iter()
            .filter_map(|c| c.mesh(&self.data))
            .collect()
    }

    /// The world range of all the mesh vertices (12-bit fixed point; `÷ 4096` = world). `None` if
    /// there are no meshes.
    pub fn mesh_bounds(&self) -> Option<([i32; 3], [i32; 3])> {
        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        let mut some = false;
        for m in self.cell_meshes() {
            for v in &m.vertices {
                for k in 0..3 {
                    min[k] = min[k].min(v[k]);
                    max[k] = max[k].max(v[k]);
                }
                some = true;
            }
        }
        some.then_some((min, max))
    }

    /// The MATERIAL records of the 1st section of the `.trk`, the ones the renderer uses: a count
    /// and then 28 bytes each. A face points to its record by the 0-based id at `+0x10`.
    pub fn materials(&self) -> Vec<RecordMaterial> {
        let Some(b) = self.data.get(0x20..0x24) else {
            return Vec::new();
        };
        let count = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
        // Sanity check: an absurd count means the file does not have this table.
        if count == 0 || count > 4096 {
            return Vec::new();
        }
        (0..count)
            .filter_map(|i| self.data.get(0x24 + i * 28..0x24 + i * 28 + 28))
            .map(|r| RecordMaterial {
                raw: r.try_into().expect("28 bytes"),
            })
            .collect()
    }

    /// The engine's texture ids of each material record, in file order (the index of the vector is
    /// the face id, 0-based).
    pub fn ids_texture(&self) -> Vec<Option<i32>> {
        self.materials()
            .iter()
            .map(|m| {
                let v = m.texture_id();
                (v >= 0).then_some(v)
            })
            .collect()
    }
}

/// A material record of a track `.trk` (28 bytes; see [`TrkFile::materials`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordMaterial {
    /// The raw 28 bytes.
    pub raw: [u8; RECORD_MATERIAL_LEN],
}

impl RecordMaterial {
    /// The colour (`+0x00..+0x02`, 3 bytes of 6 bits; the loader multiplies them by 4 up to
    /// `0xFF`).
    pub fn color(&self) -> [u8; 3] {
        [self.raw[0], self.raw[1], self.raw[2]]
    }

    /// The colour as the engine stores it (`×4`, saturated at `0xFF`).
    pub fn color8(&self) -> [u8; 3] {
        self.color().map(|c| (c as u16 * 4).min(0xFF) as u8)
    }

    /// The engine's texture id (`u16` at `+0x08`) = `99 + .tex node index`; `-1` if there is none.
    pub fn texture_id(&self) -> i32 {
        u16::from_le_bytes([self.raw[0x08], self.raw[0x09]]) as i32
    }

    /// The 2nd texture (`u16` at `+0x10`; `0xFFFF` = none).
    pub fn second_texture_id(&self) -> Option<i32> {
        let v = u16::from_le_bytes([self.raw[0x10], self.raw[0x11]]);
        (v != 0xFFFF).then_some(v as i32)
    }
}

/// A text name in a block (NUL-terminated), if it is all printable.
fn name_at(b: &[u8], at: usize, len: usize) -> Option<String> {
    if at + len > b.len() {
        return None;
    }
    let end = (at..at + len).find(|&i| b[i] == 0).unwrap_or(at + len);
    let s = std::str::from_utf8(&b[at..end]).ok()?;
    (!s.is_empty() && s.bytes().all(|c| (0x20..0x7f).contains(&c))).then(|| s.to_string())
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// The named sections of a `.trk` (useful to explore/debug the format).
pub fn scan_sections(b: &[u8]) -> Vec<Section> {
    find_sections(b)
}

/// The named sections: `[name 0x40]` at the start of the file and then each `[sentinel][flag][name
/// 0x40]`.
fn find_sections(b: &[u8]) -> Vec<Section> {
    let mut out = Vec::new();

    // The 1st name is at offset 0 (without a sentinel before).
    if let Some(name) = name_at(b, 0, NAME_LEN) {
        if name.len() >= 3 {
            out.push(Section {
                name,
                name_offset: 0,
                data_offset: NAME_LEN,
                data_end: 0,
            });
        }
    }

    let mut o = 4usize;
    while o + 5 + NAME_LEN <= b.len() {
        if u32_at(b, o - 4) == SENTINEL && b[o] <= 1 {
            if let Some(name) = name_at(b, o + 1, NAME_LEN) {
                if name.len() >= 3 {
                    out.push(Section {
                        name,
                        name_offset: o + 1,
                        data_offset: o + 1 + NAME_LEN,
                        data_end: o - 4,
                    });
                }
            }
        }
        o += 1;
    }

    // `data_end` of each section = the sentinel of the next one; that of the last one ends the loop
    // of names.
    for i in 0..out.len().saturating_sub(1) {
        out[i].data_end = out[i + 1].data_end;
    }
    if let Some(last) = out.last_mut() {
        if let Some(end) = find_grid_start(b, last.name_offset + NAME_LEN) {
            last.data_end = end - 5;
        }
    }
    out
}

/// The first pair of consecutive dwords, both in `1..=MAX_DIM`, from `at`.
fn find_dims(b: &[u8], at: usize) -> Option<(usize, u32, u32)> {
    let end = (at + 0x100).min(b.len().saturating_sub(8));
    let mut o = at;
    while o < end {
        let n = u32_at(b, o);
        let m = u32_at(b, o + 4);
        if (1..=MAX_DIM).contains(&n) && (1..=MAX_DIM).contains(&m) {
            return Some((o, n, m));
        }
        o += 1;
    }
    None
}

/// The byte after the first `[0xFFFFFFFF][0x00]` from `from`.
fn find_grid_start(b: &[u8], from: usize) -> Option<usize> {
    let mut o = from;
    while o + 5 <= b.len() {
        if u32_at(b, o) == SENTINEL && b[o + 4] == 0 {
            return Some(o + 5);
        }
        o += 1;
    }
    None
}

/// Reads a cell from `p`. Returns `(cell, next offset)`.
fn read_cell(b: &[u8], p: usize, index: usize) -> Result<(Cell, usize), TrkError> {
    if p + 4 > b.len() {
        return Err(TrkError::Truncated { at: p });
    }
    let flag = u32_at(b, p);
    let mut cell = Cell {
        index,
        offset: p,
        empty: flag != 0,
        ..Default::default()
    };
    let mut q = p + 4;
    if cell.empty {
        return Ok((cell, q));
    }
    for k in 0..5 {
        if q >= b.len() {
            return Err(TrkError::Truncated { at: q });
        }
        let raw = b[q];
        cell.counts[k] = raw;
        q += 1;
        let c = raw as i8 as i32;
        if c <= 0 {
            continue;
        }
        let n = c as usize;
        if k == 4 {
            if q + n * EDGE_SIZE > b.len() {
                return Err(TrkError::Truncated { at: q });
            }
            for t in 0..n {
                let o = q + t * EDGE_SIZE;
                let mut e = [0i16; EDGE_SHORTS];
                for (s, slot) in e.iter_mut().enumerate() {
                    *slot = i16::from_le_bytes([b[o + s * 2], b[o + s * 2 + 1]]);
                }
                cell.edges.push(e);
            }
            q += n * EDGE_SIZE;
        } else {
            if q + n * LIST_ENTRY_SIZE > b.len() {
                return Err(TrkError::Truncated { at: q });
            }
            let mut list = Vec::with_capacity(n);
            for t in 0..n {
                let o = q + t * LIST_ENTRY_SIZE;
                list.push((
                    u16::from_le_bytes([b[o], b[o + 1]]),
                    u16::from_le_bytes([b[o + 2], b[o + 3]]),
                ));
            }
            cell.lists[k] = list;
            q += n * LIST_ENTRY_SIZE;
        }
    }
    Ok((cell, q))
}

fn i32_at(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Does a cell name (`"Z{col}-X{row}-T"`) start at offset `at`?
fn saw_cell_name(b: &[u8], at: usize) -> bool {
    at + CELL_NAME_LEN + 3 <= b.len()
        && b[at] == b'Z'
        && b[at + 2] == b'-'
        && b[at + 3] == b'X'
        && b[at + 5] == b'-'
        && b[at + 6] == b'T'
        && b[at + 7] == 0
        && &b[at + 8..at + 11] == b"ACK"
}

/// Walks the stream of records of a section and returns the cell records found.
pub fn scan_cell_records(b: &[u8], from: usize, to: usize, cols: u32) -> Vec<CellRecord> {
    let mut hits = Vec::new();
    let mut p = from;
    // The type byte (`0x01`) comes right before the name. The end of the section may fall in the
    // middle of the last record.
    while p < to && p + 1 + CELL_NAME_LEN + 3 <= b.len() {
        if b[p] == CELL_TYPE && saw_cell_name(b, p + 1) {
            hits.push(p);
            p += 1;
        } else {
            p += 1;
        }
    }

    let cols = cols.max(1);
    let mut out = Vec::with_capacity(hits.len());
    for (k, &at) in hits.iter().enumerate() {
        let name_end = b[at + 1..at + 1 + CELL_NAME_LEN]
            .iter()
            .position(|&c| c == 0)
            .map(|n| at + 1 + n)
            .unwrap_or(at + 1 + CELL_NAME_LEN);
        let name = String::from_utf8_lossy(&b[at + 1..name_end]).into_owned();
        // The true position is the order in the stream (see `CellRecord`).
        let row = (k as u32) / cols;
        let col = (k as u32) % cols;
        let end = hits.get(k + 1).copied().unwrap_or(to).min(b.len());
        let payload_start = (at + CELL_RECORD_LEN).min(end);
        let with_mesh = b.get(at + CELL_FLAG_OFFSET) == Some(&1);
        let regions = match hits.get(k + 1) {
            Some(&next) if with_mesh && next >= at + CELL_RECORD_LEN + CELL_FROM_REGIONS_NEXT => {
                let o = next - CELL_FROM_REGIONS_NEXT;
                Some(u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]))
            }
            _ => None,
        };
        out.push(CellRecord {
            offset: at,
            name,
            col,
            row,
            payload: payload_start..end,
            regions,
        });
    }
    out
}

/// The character with which the file writes an index in a cell name: `'0' + index`, upper-cased.
/// That is why names repeat for large indices.
pub fn label_char(index: u32) -> char {
    let byte = ((b'0' as u32 + index) & 0xFF) as u8;
    char::from(byte).to_ascii_uppercase()
}

/// The name the file gives to cell `(col, row)`: `"Z{col}-X{row}-T"`, with each index written by
/// [`label_char`].
pub fn cell_label(col: u32, row: u32) -> String {
    format!("Z{}-X{}-T", label_char(col), label_char(row))
}

/// Reads the mesh of a cell: the 4-byte field, the vertex count, the vertices, the box, the
/// triangles, the lists and the face vertices.
pub fn parse_cell_mesh(b: &[u8], rec: &CellRecord) -> Option<CellMesh> {
    let start = rec.payload.start;
    let end = rec.payload.end.min(b.len());
    if start + MESH_COUNT_OFFSET + 4 > end {
        return None;
    }
    let count_at = start + MESH_COUNT_OFFSET;
    let count = i32_at(b, count_at);
    if count <= 0 || count as usize > MESH_MAX_VERTICES {
        return None;
    }
    let count = count as usize;
    let end_vertices = count_at + 4 + count * 12;
    let need = end_vertices + MESH_BOUNDS_SHORTS * 2;
    if need > end {
        return None;
    }
    let mut vertices = Vec::with_capacity(count);
    for i in 0..count {
        let o = count_at + 4 + i * 12;
        let x = i32_at(b, o);
        let y = i32_at(b, o + 4);
        let z = i32_at(b, o + 8);
        // The engine keeps the vertices in `i16`: if they do not fit, the record is not a mesh.
        for v in [x, y, z] {
            if !(-32768..=32767).contains(&v) {
                return None;
            }
        }
        vertices.push([x, y, z]);
    }

    // --- box, triangles and face vertices. Box: 6 `i16` (`min x`, `max x`, `min y`, `max y`, `min
    // z`, `max z`)
    let mut bounds = [0i16; MESH_BOUNDS_SHORTS];
    if end_vertices + MESH_BOUNDS_SHORTS * 2 <= end {
        for (k, s) in bounds.iter_mut().enumerate() {
            let o = end_vertices + k * 2;
            *s = i16::from_le_bytes([b[o], b[o + 1]]);
        }
    } else {
        return Some(CellMesh {
            record_offset: rec.offset,
            start,
            unknown0: i32_at(b, start),
            vertex_count: count,
            vertices,
            bounds,
            faces: Vec::new(),
            face_vertices: Vec::new(),
            face_list_gap: 0,
            objects: Vec::new(),
            field_before_face_vertices: None,
            bsp_root: None,
        });
    }

    // Triangles: `count2` × `0x1C` bytes: `+0` index of the 1st face vertex, `+4..+0xB` the plane
    // (4 `i16`), `+0xC..+0x1B` the 4 `i32`.
    let mut faces = Vec::new();
    let p0 = end_vertices + MESH_BOUNDS_SHORTS * 2;

    let mut p = p0;
    let mut ok_faces = false;
    if p0 + 4 <= end {
        let count2 = i32_at(b, p0);
        if count2 > 0
            && (count2 as usize) <= MESH_MAX_FACES
            && p0 + 4 + count2 as usize * FACE_RECORD_SIZE <= end
        {
            let n = count2 as usize;
            let mut lists = Vec::with_capacity(n);
            let mut valid = true;
            for i in 0..n {
                let o = p0 + 4 + i * FACE_RECORD_SIZE;
                let first = i32_at(b, o);
                if first < 0 || first as usize > MESH_MAX_FACE_VERTICES {
                    valid = false;
                    break;
                }
                let mut plane = [0i16; 4];
                for (k, s) in plane.iter_mut().enumerate() {
                    let q = o + 4 + k * 2;
                    *s = i16::from_le_bytes([b[q], b[q + 1]]);
                }
                let mut extra = [0i32; 4];
                for (k, e) in extra.iter_mut().enumerate() {
                    *e = i32_at(b, o + 0xC + k * 4);
                }
                lists.push(MeshFace {
                    first: first as usize,
                    plane,
                    extra,
                });
            }
            if valid {
                faces = lists;
                p = p0 + 4 + n * FACE_RECORD_SIZE;
                ok_faces = true;
            }
        }
    }

    // Between the triangles and the face vertices there are two more lists: `n36` records of `0x24`
    // bytes and `n8` records of 8 bytes.
    let mut face_vertices = Vec::new();
    let mut face_list_gap = 0usize;
    let mut objects: Vec<MeshObject> = Vec::new();
    let mut field_before: Option<i32> = None;
    let mut bsp_root: Option<i32> = None;
    if ok_faces {
        let mut q = p;
        let mut n36 = 0i32;
        if q + 4 <= end {
            n36 = i32_at(b, q);
            q += 4;
        }
        if n36 >= 0
            && (n36 as usize) <= MESH_MAX_FACES
            && q + n36 as usize * INDEX_RECORD_SIZE <= end
        {
            // The records are the objects of the section, see `MeshObject`.
            objects.reserve(n36 as usize);
            for i in 0..n36 as usize {
                let o = q + i * INDEX_RECORD_SIZE;
                let mut raw = [0u8; INDEX_RECORD_SIZE];
                raw.copy_from_slice(&b[o..o + INDEX_RECORD_SIZE]);
                objects.push(MeshObject { raw });
            }
            q += n36 as usize * INDEX_RECORD_SIZE;
            face_list_gap = q - p;
            if q + 4 <= end {
                field_before = Some(i32_at(b, q));
                q += 4;
                let count3 = if q + 4 <= end { i32_at(b, q) } else { 0 };
                if count3 > 0 && (count3 as usize) <= MESH_MAX_FACE_VERTICES {
                    let n = count3 as usize;
                    if q + 4 + n * FACE_VERTEX_SIZE <= end {
                        let mut fvs = Vec::with_capacity(n);
                        let mut valid = true;
                        for i in 0..n {
                            let o = q + 4 + i * FACE_VERTEX_SIZE;
                            let raw = i32_at(b, o);
                            // The low 16 bits = position index; the high ones = colour index.
                            let pos = (raw & 0xFFFF) as usize;
                            if pos >= count {
                                valid = false;
                                break;
                            }
                            let mut uv = [0f32; 4];
                            for (k, u) in uv.iter_mut().enumerate() {
                                let t = o + 4 + k * 4;
                                *u = f32::from_le_bytes([b[t], b[t + 1], b[t + 2], b[t + 3]]);
                            }
                            fvs.push(MeshFaceVertex {
                                position: pos,
                                color_index: (raw >> 16) as u16,
                                uv,
                            });
                        }
                        // In almost all cells the number of face vertices is 3 × the number of
                        // triangles; the few extra ones are ignored.
                        let fit = faces.iter().all(|f| f.first + 3 <= fvs.len());
                        if valid && fit && fvs.len() >= faces.len() * 3 {
                            if q + 4 + n * FACE_VERTEX_SIZE + 4 <= end {
                                bsp_root = Some(i32_at(b, q + 4 + n * FACE_VERTEX_SIZE));
                            }
                            face_vertices = fvs;
                        }
                    }
                }
            }
        }
    }

    Some(CellMesh {
        record_offset: rec.offset,
        start,
        unknown0: i32_at(b, start),
        vertex_count: count,
        vertices,
        bounds,
        faces,
        face_vertices,
        face_list_gap,
        objects,
        field_before_face_vertices: field_before,
        bsp_root,
    })
}
