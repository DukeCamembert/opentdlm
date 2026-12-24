//! The world: tracks (cells, meshes, trackside panels) and weather (sky + fog), built from what
//! `lm24-data` reads.
//!
//! Pure Rust, no drawing: the world's structure and the ground geometry used by the physics (wheel
//! contact). The drawing is in [`crate::render`], which reads this module.
//!
//! Cells are placed by their order in the stream (`k → (k/m, k%m)`), never by their name. Faces and
//! panels resolve their textures with different rules ([`face_texture`] and the panel one); do not
//! mix them.

use std::fmt;
use std::path::{Path, PathBuf};

use lm24_data::weather_24h::SECONDS_PER_DAY;
use lm24_data::colour::{ColourSet, Rgb, TrackColour};
use lm24_data::edge_objects::{self, Board};
use lm24_data::tex::TexFile;
use lm24_data::trk::{CellMesh, CellRecord, RecordMaterial, TrkError, TrkFile};
use lm24_data::trk_fields::face_fields;
use lm24_data::ws::{WeatherCondition, WeatherScript};

use crate::ground::{self, GroundContact, Plane, GroundTriangle, UNITS_PER_WORLD};

/// Grid step in world units: `0x2000` = 2.0 (`edge_objects::GRID_STEP`).
pub const GRID_STEP: f32 = 2.0;

/// How far the reference point of [`Track::ls_start`] is moved back behind the 1st camera, in `E`.
/// Not a value of the original: it only serves the tools (the viewer, the examples) to put the
/// camera near the road. The race start is the grid place (`FUN_00420fa0`/`FUN_00421470`,
/// `lm24-app` `race::node_start`).
pub const GRID_BEHIND: f32 = 2.4;

/// The smallest engine id: `99`. Below it, the id would go to a `d3ddll` table that is never
/// written.
pub const TEX_ID_MINIMUM: i32 = 99;

/// Search margin for cells in the ground contact, in world units: meshes can extend outside their
/// cell (`±2.95 u` on `track02`), so the segment box is widened.
pub const GROUND_MARGIN: f32 = 2.0 * GRID_STEP;

/// A face for drawing: three world vertices, the UVs of both passes and the colour index into the
/// mesh palette. The physics only needs [`GroundTriangle`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellFace {
    /// The three vertices, in world space.
    pub vertices: [[f32; 3]; 3],
    /// UVs of the first pass (`uv[0]`/`uv[1]` of each face vertex).
    pub uv: [[f32; 2]; 3],
    /// UVs of the second pass (`+0xC`/`+0x10`, `uv[2]`/`uv[3]`).
    pub uv2: [[f32; 2]; 3],
    /// Colour index of each vertex into the mesh palette (`mesh + 0xC0`, 4-byte colours).
    pub color: [u16; 3],
    /// Raw `+0x10` of the face: material record index (0-based).
    pub material: i32,
    /// Material code (byte `+0x0D`, bits `0..4`), for table `DAT_004a7900` (`1 << code`).
    pub material_code: u8,
    /// Byte `+0x0D`: bit `0x20` turns texture wrap on.
    pub wrap: bool,
    /// Byte `+0x0D`: bit `0x80` = no back-face culling.
    pub nocull: bool,
}

/// A track cell, placed by its stream order, with its mesh in world space.
#[derive(Debug, Clone)]
pub struct Cell {
    /// Stream index (`0..n×m`, the column varies fastest).
    pub index: usize,
    /// Grid row (`k / m`).
    pub line: u32,
    /// Grid column (`k % m`).
    pub column: u32,
    /// The name in the file, a lossy label (`'0' + index` in upper case: 49..74 collide with
    /// 17..42). Only for checking.
    pub label: String,
    /// Cell position in the world, in `E`: the game's position (`cell+0x20/24/28` ÷ 4096,
    /// [`Track::from_trk`]), or `(step × line, 0, step × column)` for hand-made cells.
    pub origin: [f32; 3],
    /// Mesh vertices in world space (`origin + local ÷ 4096`). Empty without a mesh.
    pub vertices: Vec<[f32; 3]>,
    /// Ground triangles in world space, tested by the physics.
    pub triangles: Vec<GroundTriangle>,
    /// Faces for drawing, in world space and file order; used by [`crate::render`].
    pub faces: Vec<CellFace>,
    /// Local mesh box (6 `i16`, 12 bits): `min x, max x, min y, max y, min z, max z` (`+0xC8` in
    /// `WheelContactFallback`).
    pub box_: [i16; 6],
    /// The 4-byte field before the mesh count: the column's world coordinate (12 bits), which grows
    /// by exactly `0x2000` per column. An independent witness of the stream order. `None` without a
    /// mesh.
    pub column_coordinate: Option<i32>,
    /// The mesh colours (palette `+0xc0`); see [`CellColors`].
    pub colors: CellColors,
    /// Regions (`cell+0x40`, [`lm24_data::trk::CellRecord::regions`]; 0 without a mesh): the cell
    /// and its objects are not drawn when `regions & 0x6fd424 != 0`.
    pub regions: u32,
}

/// What gives a cell its per-vertex colour (`FUN_0044fa50` reads `palette[colour index]`):
///
/// - `palette`: the table of size `c48`, zeroed, with the file's `ca` records (`FUN_00455540`);
/// - the lists that write to it each frame.
#[derive(Debug, Clone, Default)]
pub struct CellColors {
    pub palette: Vec<[u8; 3]>,
    pub records_g: Vec<lm24_data::trk_fields::PaletteRecord>,
    pub groups: Vec<lm24_data::lmcars_body::ColorGroup>,
}

impl Cell {
    /// Whether the cell has a mesh.
    pub fn has_mesh(&self) -> bool {
        !self.vertices.is_empty()
    }

    /// Contact of a segment with this cell's ground (`WheelGroundContact` `0x442250`, no radius);
    /// see [`ground::wheel_contact`].
    pub fn contact(&self, a: [f32; 3], b: [f32; 3]) -> Option<GroundContact> {
        ground::wheel_contact(&self.triangles, a, b)
    }

    /// The mesh box in world space (`min`, `max`), or `None` without a mesh: the local box plus
    /// [`Cell::origin`].
    pub fn box_in_world(&self) -> Option<([f32; 3], [f32; 3])> {
        if !self.has_mesh() {
            return None;
        }
        let f = |v: i16| v as f32 / UNITS_PER_WORLD;
        Some((
            [
                self.origin[0] + f(self.box_[0]),
                self.origin[1] + f(self.box_[2]),
                self.origin[2] + f(self.box_[4]),
            ],
            [
                self.origin[0] + f(self.box_[1]),
                self.origin[1] + f(self.box_[3]),
                self.origin[2] + f(self.box_[5]),
            ],
        ))
    }
}

/// A built track: the cells in order, the materials and the panels.
#[derive(Debug, Clone)]
pub struct Track {
    /// First section name of the `.trk` (e.g. `TRACK02`).
    pub name: String,
    /// Grid dimensions `(n, m)`.
    pub dims: (u32, u32),
    /// Grid step (2.0).
    pub this_step: f32,
    /// Grid base on `z` (in `E`): `origin_z − step × column`, a constant per track.
    pub displacement_z: f32,
    /// Grid base on `x` (in `E`): `origin_x − step × line`. 0 on hand-made tracks.
    pub displacement_x: f32,
    /// The cells, in stream order.
    pub cells: Vec<Cell>,
    /// The material table (28-byte records), which resolves the face textures.
    pub materials: Vec<RecordMaterial>,
    /// The resolved trackside panels ([`edge_objects::boards`]).
    pub panels: Vec<Board>,
    /// The track's normal pool (first `.trk` section; `*(DAT_006fba10 + 0x14)`), indexed by bit 15
    /// entries of the cells' `c52`.
    pub normal: Vec<[i16; 3]>,
    /// Grid meshes for the wheel fallback (`WheelContactFallback`,
    /// [`lm24_data::resource_wheel::GridMeshes`]); `None` on hand-made tracks.
    pub resource_meshes: Option<std::sync::Arc<lm24_data::resource_wheel::GridMeshes>>,
}

impl Track {
    /// Builds the track from a parsed `.trk`. Cells keep their order: `cells[k]` has `index = k`,
    /// `line = k / m`, `column = k % m`.
    pub fn from_trk(t: &TrkFile) -> Self {
        let name = t
            .sections
            .first()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let materials = t.materials();
        let records = t.cell_records();
        // The cell in the game frame (`ReadTrackMeshRecords` `0x455fa0`: `cell+0x20/24/28` = the
        // record's triple + the root `DAT_006f580c`).
        let game_t = game_translation(t, &records);
        let mut cells = Vec::with_capacity(records.len());
        for (k, rec) in records.iter().enumerate() {
            let mut cell = match rec.mesh(t.bytes()) {
                Some(m) => {
                    let origin = match t.cell_position_in_game(rec) {
                        Some(g) => g.map(|c| c as f32 / UNITS_PER_WORLD),
                        None => {
                            let o = cell_origin_with_coordinate(
                                rec.row,
                                rec.col,
                                GRID_STEP,
                                Some(m.unknown0),
                            );
                            [o[0] + game_t[0], o[1] + game_t[1], o[2] + game_t[2]]
                        }
                    };
                    mesh_cell_in_origin(rec, &m, origin, &materials)
                }
                None => Cell {
                    index: k,
                    line: rec.row,
                    column: rec.col,
                    label: rec.name.clone(),
                    origin: {
                        let o = cell_origin(rec.row, rec.col, GRID_STEP);
                        // The grid column (without `unknown0`) with the same `z` base as the
                        // others.
                        let z0 = grid_displacement_z(t, &records);
                        [o[0] + game_t[0], o[1] + game_t[1], o[2] + z0 + game_t[2]]
                    },
                    vertices: Vec::new(),
                    triangles: Vec::new(),
                    faces: Vec::new(),
                    box_: [0; 6],
                    column_coordinate: None,
                    colors: CellColors::default(),
                    regions: rec.regions.unwrap_or(0),
                },
            };
            cell.colors = cell_colors(t.bytes(), rec);
            // Position of the track object in `u` (`cell+0x20/0x28`) for the contact.
            if let Some(g) = t.cell_position_in_game(rec) {
                for tri in &mut cell.triangles {
                    if let Some(l) = &mut tri.local {
                        l.pos_object_u = Some(g);
                    }
                }
            }
            cell.index = k;
            cells.push(cell);
        }
        // The panels come in the rewrite's grid and go through the same translation.
        let mut panels = edge_objects::boards(t);
        for q in &mut panels {
            for k in 0..3 {
                q.cell_origin[k] += game_t[k];
                q.position[k] += game_t[k];
            }
        }
        Self {
            name,
            dims: t.dims,
            this_step: GRID_STEP,
            displacement_z: cell_displacement_z(&cells, GRID_STEP),
            displacement_x: cell_displacement_x(&cells, GRID_STEP),
            cells,
            materials,
            panels,
            normal: lm24_data::trk_fields::track_normal(t),
            resource_meshes: lm24_data::resource_wheel::GridMeshes::from_trk(t).map(std::sync::Arc::new),
        }
    }

    /// Cell `(line, column)`, `None` outside the grid.
    pub fn cell(&self, line: u32, column: u32) -> Option<&Cell> {
        let (n, m) = self.dims;
        if line >= n || column >= m {
            return None;
        }
        self.cells.get((line * m + column) as usize)
    }

    /// The cells with a mesh.
    pub fn cells_with_mesh(&self) -> impl Iterator<Item = &Cell> {
        self.cells.iter().filter(|c| c.has_mesh())
    }

    /// How many ground triangles the track has.
    pub fn n_triangles(&self) -> usize {
        self.cells.iter().map(|c| c.triangles.len()).sum()
    }

    /// Contact of a wheel with the ground: the segment A→B (in world space) against the triangles
    /// of the candidate cells, which are those covered by the segment box widened by
    /// [`GROUND_MARGIN`].
    pub fn wheel_contact(&self, a: [f32; 3], b: [f32; 3]) -> Option<GroundContact> {
        let (n, m) = self.dims;
        if self.cells.is_empty() {
            return None;
        }
        let m_ = GROUND_MARGIN;
        let (x0, x1) = (a[0].min(b[0]) - m_, a[0].max(b[0]) + m_);
        let (z0, z1) = (a[2].min(b[2]) - m_, a[2].max(b[2]) + m_);
        let lim = |v: f32, base: f32, dim: u32| -> u32 {
            let i = ((v - base) / self.this_step).floor();
            if i < 0.0 {
                0
            } else if i >= dim as f32 {
                dim - 1
            } else {
                i as u32
            }
        };
        let (l0, l1) = (
            lim(x0, self.displacement_x, n),
            lim(x1, self.displacement_x, n),
        );
        let (c0, c1) = (
            lim(z0, self.displacement_z, m),
            lim(z1, self.displacement_z, m),
        );
        for line in l0..=l1 {
            for column in c0..=c1 {
                let Some(cel) = self.cell(line, column) else {
                    continue;
                };
                if let Some(c) = cel.contact(a, b) {
                    return Some(c);
                }
            }
        }
        None
    }

    /// The box of the whole track in world space, or `None` without meshes.
    pub fn world_box(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        let mut some = false;
        for c in self.cells_with_mesh() {
            let (a, b) = c.box_in_world().expect("has a mesh");
            for k in 0..3 {
                min[k] = min[k].min(a[k]);
                max[k] = max[k].max(b[k]);
            }
            some = true;
        }
        some.then_some((min, max))
    }

    /// `.tex` index of the face whose `+0x10` is `index` ([`face_texture`]).
    pub fn face_texture(&self, index: i32) -> Option<usize> {
        face_texture(&self.materials, index)
    }
}

/// Position of cell `(line, column)` on the plain grid: `(step × line, 0, step × column)`, without
/// the track's absolute offset (for cells without a mesh).
pub fn cell_origin(line: u32, column: u32, this_step: f32) -> [f32; 3] {
    [this_step * line as f32, 0.0, this_step * column as f32]
}

/// Absolute origin of a cell: the row from the grid and the column from the `.trk` world coordinate
/// (`coordinate ÷ 4096`) when present; otherwise [`cell_origin`].
pub fn cell_origin_with_coordinate(
    line: u32,
    column: u32,
    this_step: f32,
    coordinate: Option<i32>,
) -> [f32; 3] {
    match coordinate {
        Some(c) => [this_step * line as f32, 0.0, c as f32 / UNITS_PER_WORLD],
        None => cell_origin(line, column, this_step),
    }
}

/// Track translation on `z`: the constant between the column's absolute coordinate and the grid,
/// taken from the cells with a mesh. 0 if there is none.
pub fn cell_displacement_z(cells: &[Cell], this_step: f32) -> f32 {
    for c in cells {
        if c.column_coordinate.is_some() {
            return c.origin[2] - this_step * c.column as f32;
        }
    }
    0.0
}

/// Grid base on `x`: `origin_x − step × line`, taken from the cells with a mesh. 0 if there is
/// none.
pub fn cell_displacement_x(cells: &[Cell], this_step: f32) -> f32 {
    for c in cells {
        if c.column_coordinate.is_some() {
            return c.origin[0] - this_step * c.line as f32;
        }
    }
    0.0
}

/// Translation from the grid frame (`step × line`, 0, `unknown0 ÷ 4096`) to the game frame
/// (`TrkFile::cell_position_in_game`), from the first cell with a mesh.
pub fn game_translation(t: &TrkFile, records: &[CellRecord]) -> [f32; 3] {
    records
        .iter()
        .find_map(|rec| {
            let m = rec.mesh(t.bytes())?;
            let g = t.cell_position_in_game(rec)?;
            let o =
                cell_origin_with_coordinate(rec.row, rec.col, GRID_STEP, Some(m.unknown0));
            Some([
                g[0] as f32 / UNITS_PER_WORLD - o[0],
                g[1] as f32 / UNITS_PER_WORLD - o[1],
                g[2] as f32 / UNITS_PER_WORLD - o[2],
            ])
        })
        .unwrap_or([0.0; 3])
}

/// Grid base on `z` before the translation to the game frame, for cells without a mesh.
fn grid_displacement_z(t: &TrkFile, records: &[CellRecord]) -> f32 {
    records
        .iter()
        .find_map(|rec| {
            let m = rec.mesh(t.bytes())?;
            Some(m.unknown0 as f32 / UNITS_PER_WORLD - GRID_STEP * rec.col as f32)
        })
        .unwrap_or(0.0)
}

/// Builds a [`Cell`] from a record and its mesh, at the grid origin; see [`mesh_cell_in_origin`].
pub fn mesh_cell(
    rec: &CellRecord,
    mesh: &CellMesh,
    this_step: f32,
    materials: &[RecordMaterial],
) -> Cell {
    let origin = cell_origin_with_coordinate(rec.row, rec.col, this_step, Some(mesh.unknown0));
    mesh_cell_in_origin(rec, mesh, origin, materials)
}

/// Builds a [`Cell`] with the mesh at `origin` (in `E`): `world = origin + local ÷ 4096`, and the
/// plane becomes `d' = d + n·origin`.
pub fn mesh_cell_in_origin(
    rec: &CellRecord,
    mesh: &CellMesh,
    origin: [f32; 3],
    materials: &[RecordMaterial],
) -> Cell {
    let to_world = |v: &[i32; 3]| -> [f32; 3] {
        [
            origin[0] + v[0] as f32 / UNITS_PER_WORLD,
            origin[1] + v[1] as f32 / UNITS_PER_WORLD,
            origin[2] + v[2] as f32 / UNITS_PER_WORLD,
        ]
    };

    let vertices: Vec<[f32; 3]> = mesh.vertices.iter().map(to_world).collect();

    let mut triangles = Vec::with_capacity(mesh.faces.len());
    let mut faces = Vec::with_capacity(mesh.faces.len());
    for (fi, f) in mesh.faces.iter().enumerate() {
        let Some(fvs) = mesh.face_vertices.get(f.first..f.first + 3) else {
            continue;
        };
        let mut idx = [0u32; 3];
        let mut vs = [[0.0f32; 3]; 3];
        let mut ok = true;
        for k in 0..3 {
            match mesh.vertices.get(fvs[k].position) {
                Some(v) => {
                    idx[k] = fvs[k].position as u32;
                    vs[k] = to_world(v);
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let ff = face_fields(f);
        let material = ff.index() as i32;
        let flags = ((ff.at_0xc >> 8) & 0xFF) as u8;
        triangles.push(GroundTriangle {
            vertices: vs,
            indices: idx,
            plane: Plane::da_q12(f.plane).shifted(origin),
            plane_q12: f.plane,
            material,
            material_code: materials
                .get(material.max(0) as usize)
                .map(|m| m.raw[0x03])
                .unwrap_or(0),
            // Byte `+0x0D` of the face (bits 0..4 = code, 0x20 = wrap, 0x80 = no culling).
            flags,
            face: fi,
            face_node: (ff.at_0xc >> 16) as u16,
            local: Some(ground::TriangleLocation {
                // `.trk` i32 → the game's i16 (`mesh+0x54`).
                vertices: [
                    mesh.vertices[fvs[0].position].map(|c| c as i16),
                    mesh.vertices[fvs[1].position].map(|c| c as i16),
                    mesh.vertices[fvs[2].position].map(|c| c as i16),
                ],
                pos_object_u: None,
            }),
        });
        // The same face with what the drawing needs (UVs of both passes and the colour index).
        faces.push(CellFace {
            vertices: vs,
            uv: [
                [fvs[0].uv[0], fvs[0].uv[1]],
                [fvs[1].uv[0], fvs[1].uv[1]],
                [fvs[2].uv[0], fvs[2].uv[1]],
            ],
            uv2: [
                [fvs[0].uv[2], fvs[0].uv[3]],
                [fvs[1].uv[2], fvs[1].uv[3]],
                [fvs[2].uv[2], fvs[2].uv[3]],
            ],
            color: [fvs[0].color_index, fvs[1].color_index, fvs[2].color_index],
            material,
            material_code: ff.code_material(),
            wrap: ff.wrap(),
            nocull: ff.nocull(),
        });
        // Faces with 4 and 5 corners are a fan (`DrawPrim` type 6): besides triangle (0,1,2), the
        // (0,k,k+1) ones.
        let end = mesh
            .faces
            .get(fi + 1)
            .map(|g| g.first)
            .unwrap_or(mesh.face_vertices.len());
        let n_corners = end.saturating_sub(f.first).clamp(3, 5);
        for k in 2..n_corners.saturating_sub(1) {
            let Some(fv0) = mesh.face_vertices.get(f.first) else {
                break;
            };
            let (Some(fva), Some(fvb)) = (
                mesh.face_vertices.get(f.first + k),
                mesh.face_vertices.get(f.first + k + 1),
            ) else {
                break;
            };
            let corner = [fv0, fva, fvb];
            let mut vs = [[0.0f32; 3]; 3];
            let mut ok = true;
            for (j, c) in corner.iter().enumerate() {
                match mesh.vertices.get(c.position) {
                    Some(v) => vs[j] = to_world(v),
                    None => ok = false,
                }
            }
            if !ok {
                continue;
            }
            faces.push(CellFace {
                vertices: vs,
                uv: corner.map(|c| [c.uv[0], c.uv[1]]),
                uv2: corner.map(|c| [c.uv[2], c.uv[3]]),
                color: corner.map(|c| c.color_index),
                material,
                material_code: ff.code_material(),
                wrap: ff.wrap(),
                nocull: ff.nocull(),
            });
        }
    }

    Cell {
        index: 0,
        line: rec.row,
        column: rec.col,
        label: rec.name.clone(),
        origin,
        vertices,
        triangles,
        faces,
        box_: mesh.bounds,
        column_coordinate: Some(mesh.unknown0),
        colors: CellColors::default(),
        regions: rec.regions.unwrap_or(0),
    }
}

/// The mesh colours of a cell (`trk_fields`).
pub fn cell_colors(data: &[u8], rec: &CellRecord) -> CellColors {
    use lm24_data::trk_fields as tc;
    let Some(f) = tc::walk_cell_mesh(data, rec) else {
        return CellColors::default();
    };
    let mut palette = vec![[0u8; 3]; f.counts.palette_size as usize];
    for r in tc::palette_records(data, &f) {
        if let Some(slot) = palette.get_mut(r.index as usize) {
            *slot = r.rgb;
        }
    }
    CellColors {
        palette,
        records_g: tc::c50_records(data, &f),
        groups: tc::shade_groups(data, &f),
    }
}


/// `.tex` index of a mesh face, from its `+0x10` (material record index, 0-based):
/// `table[i].texture id − 99`, where the `.trk` table holds engine ids at `+0x08`.
pub fn face_texture(materials: &[RecordMaterial], index: i32) -> Option<usize> {
    let i = usize::try_from(index).ok()?;
    let id = materials.get(i)?.texture_id();
    (id >= TEX_ID_MINIMUM).then(|| (id - TEX_ID_MINIMUM) as usize)
}

/// `.tex` index of a panel: `id − 99`, directly. The panel's `material + 8` is already an engine
/// id; going through the face table would resolve it twice and give the wrong texture.
pub fn panel_texture(id: i32) -> Option<usize> {
    (id >= TEX_ID_MINIMUM).then(|| (id - TEX_ID_MINIMUM) as usize)
}

/// A track's `.tex`, with both id rules.
#[derive(Debug, Clone, Copy)]
pub struct Textures<'a> {
    /// The parsed `.tex` (`lm24_data::tex`).
    pub tex: &'a TexFile,
}

impl<'a> Textures<'a> {
    /// Wraps a parsed `.tex`.
    pub fn new(tex: &'a TexFile) -> Self {
        Self { tex }
    }

    /// How many textures the `.tex` has.
    pub fn n(&self) -> usize {
        self.tex.textures.len()
    }
}


/// Fog of the weather condition (the `Fog*` fields of the `WCOND` in `june.ws`, passed to
/// `g_dwGfxSetFogColour`/`g_dwGfxSetFogDistance`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fog {
    /// Fog colour (`FogR`/`FogG`/`FogB`).
    pub color: Rgb,
    /// Distance (`FogDist`, in world units).
    pub distance: f32,
}

/// The weather: time, sky colour and fog. The sky colour comes from the 34 `Data\Colour\track.coN`,
/// the fog from `Data\Weather\june.ws`.
#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    /// Time of day in seconds (`DAT_0070625c`): `slot 3` × 86400 / 255, or the frontend's in
    /// sessions with a time scale ≠ 0. Without a `.coN`, the game's noon (14:00).
    pub seconds_hour: u32,
    /// `slot 5` (`0x70fbb4`): sun azimuth in degrees.
    pub sun_azimuth: u32,
    /// Name of the weather condition (`WCOND`, e.g. `Sunny`).
    pub condition: Option<String>,
    /// Sky quad colour (`slot 28`).
    pub sky: Option<Rgb>,
    /// O trio do *clear* (`slot 31`).
    pub clear: Option<Rgb>,
    /// Sun colour (`slot 7`).
    pub sun: Option<Rgb>,
    /// Fog of the condition.
    pub fog: Option<Fog>,
    /// Track ambient (`slot 2` → `DAT_006fd8ec`), the base that `FUN_0045e870` adds to the cell
    /// light (cars use `0x40`). With a time scale > 0, `FUN_00467420` recomputes it from the
    /// darkness.
    pub track_environment: Option<i32>,
    /// Tint of the `g` records (`slots 49..51` → `0x6fd940`, 128 = 1.0).
    pub ink: Option<Rgb>,
    /// Slots 23..26 of the car reflection (`FUN_00466310`): environment X/Y angles `0x6fd92e`
    /// (degrees) and intensity scale/offset (`0x7062b0`/`b4`).
    pub reflection: Option<[i32; 4]>,
    /// Index of the `.coN` and of the sky group (`DAT_006eabf8`) when the frontend chose it; `None`
    /// = chosen by condition name.
    pub color_index: Option<u32>,
}

impl Default for Weather {
    fn default() -> Self {
        Self::empty()
    }
}

impl Weather {
    /// An empty weather (no `.ws` or `.coN`): the world can still be built.
    pub fn empty() -> Self {
        Self {
            seconds_hour: lm24_data::race_24h::DEFAULT_START_SECONDS as u32,
            sun_azimuth: 0,
            condition: None,
            sky: None,
            clear: None,
            sun: None,
            fog: None,
            track_environment: None,
            ink: None,
            reflection: None,
            color_index: None,
        }
    }

    fn with_slots(
        &mut self,
        rgb: &dyn Fn(usize) -> Option<Rgb>,
        word: &dyn Fn(usize) -> Option<u32>,
        hour: Option<u32>,
    ) {
        self.track_environment = word(2).map(|v| v as i32);
        self.sun_azimuth = word(5).unwrap_or(0);
        self.ink = rgb(49);
        self.reflection = match (word(23), word(24), word(25), word(26)) {
            (Some(a), Some(b), Some(c), Some(d)) => Some([a as i32, b as i32, c as i32, d as i32]),
            _ => None,
        };
        if let Some(h) = hour {
            self.seconds_hour = h;
        }
        self.sky = rgb(28);
        self.clear = rgb(31);
        self.sun = rgb(7);
    }

    /// Fills colours and time from a `TrackColour`. The time is that of `FUN_00466310`
    /// (`0x466857`): with the clock stopped (`0x7062e4 = 0`, Practice) `0x70625c` comes from `slot
    /// 3`.
    pub fn do_track_colour(&mut self, tc: &TrackColour) {
        self.with_slots(
            &|s| tc.rgb_at(s),
            &|s| tc.word(s),
            lm24_data::colour_map::seconds_day_hour(tc),
        );
    }

    /// Sets the fog and name of the weather condition.
    pub fn with_condition(&mut self, c: &WeatherCondition) {
        self.condition = c.name.clone();
        self.fog = Some(Fog {
            color: Rgb {
                r: c.fog_r,
                g: c.fog_g,
                b: c.fog_b,
            },
            distance: c.fog_distance,
        });
    }

    /// The time as `(h, m, s)` (modulo 86400, like the game clock).
    pub fn hour(&self) -> (u32, u32, u32) {
        let s = self.seconds_hour % SECONDS_PER_DAY;
        (s / 3600, (s % 3600) / 60, s % 60)
    }

    /// Reads the installation's weather: `june.ws` (condition `condition_index`, clamped to the
    /// last) and the `track.coN` whose name in `colours.txt` contains the condition name. Never
    /// fails: what is missing stays empty.
    pub fn from_install(data: &Path, condition_index: usize) -> Self {
        Self::from_install_with_index(data, condition_index, None)
    }

    /// The same, with the `.coN` = `color_index` if given (`DAT_006eabf8`, drawn by the frontend:
    /// `frontend::practice_sky_index`). It is the index passed to `FUN_00465710` (`0x4645f7`).
    pub fn from_install_with_index(
        data: &Path,
        condition_index: usize,
        color_index: Option<u32>,
    ) -> Self {
        let mut weather = Weather::empty();
        weather.color_index = color_index;

        let conditions = std::fs::read(data.join("Weather").join("june.ws"))
            .ok()
            .map(|b| WeatherScript::from_bytes(&b))
            .map(|ws| ws.conditions)
            .unwrap_or_default();
        if !conditions.is_empty() {
            let i = condition_index.min(conditions.len() - 1);
            weather.with_condition(&conditions[i]);
        }

        if let Ok(set) = ColourSet::load(data.join("Colour")) {
            let target = weather.condition.as_deref().map(str::to_ascii_lowercase);
            let chosen = color_index.or_else(|| {
                target.and_then(|target| {
                    set.indices().into_iter().find(|i| {
                        set.name(*i)
                            .map(|n| n.to_ascii_lowercase().contains(&target))
                            .unwrap_or(false)
                    })
                })
            });
            if let Some(tc) = chosen.and_then(|i| set.get(i)) {
                weather.do_track_colour(tc);
            }
        }

        if weather.sky.is_none() {
            weather.sky = weather.fog.map(|n| n.color);
        }
        weather
    }
}


/// The built world: the track and the weather.
#[derive(Debug, Clone)]
pub struct World {
    pub track: Track,
    pub weather: Weather,
    /// The starting point of this track (from the `.ls` cameras), or `None` without cameras. See
    /// [`Start`].
    pub start: Option<Start>,
}

impl World {
    /// Builds the world from a parsed `.trk` and a weather.
    pub fn from_trk(t: &TrkFile, weather: Weather) -> Self {
        Self {
            track: Track::from_trk(t),
            weather,
            start: None,
        }
    }

    /// Builds the world of track `number` (e.g. `2` = `Data\track02\track02.trk`) from the
    /// installation at `root`.
    pub fn from_install(root: &Path, number: u32) -> Result<Self, ErrorWorld> {
        Self::from_install_with_index(root, number, None)
    }

    /// The same, with the frontend's `.coN`/sky index (`DAT_006eabf8`).
    pub fn from_install_with_index(
        root: &Path,
        number: u32,
        color_index: Option<u32>,
    ) -> Result<Self, ErrorWorld> {
        let data = lm24_core::game_dir::data_dir(root);
        let dir = format!("track{number:02}");
        let path = data.join(&dir).join(format!("{dir}.trk"));
        let t = TrkFile::open(&path).map_err(|source| ErrorWorld::Trk {
            path: path.clone(),
            source,
        })?;
        let mut world = Self::from_trk(
            &t,
            Weather::from_install_with_index(&data, 0, color_index),
        );
        let ls = data.join(&dir).join(format!("{dir}.ls"));
        world.start = world.track.ls_start(&ls);
        Ok(world)
    }
}

/// A track's starting point, taken from its `.ls` cameras (game world, 12-bit fixed point) aligned
/// with the track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Start {
    /// The starting point in world space, with `y` on the ground.
    pub point: [f32; 3],
    /// Initial direction `(dx, dz)` (from the first to the second script camera), normalised.
    pub direction: [f32; 2],
    /// How many cameras the `.ls` had (for the log).
    pub cameras: usize,
    /// Mean alignment error in units (for the log).
    pub error: f32,
}

/// Road height at `(px, pz)`: the lowest of the nearly horizontal ground triangles (`|n.y| > 0.7`)
/// containing the point in plan (roofs are above). `None` if there is none.
pub fn road_height(track: &Track, px: f32, pz: f32) -> Option<f32> {
    let mut best: Option<f32> = None;
    // The `.ls` alignment has a mean error of about 0.7 u, so the point may fall beside the
    // triangle: the nearest one is kept too.
    let mut nearest: Option<(f32, f32)> = None;
    for c in &track.cells {
        for t in &c.triangles {
            let n = t.plane.normal;
            if n[1].abs() < 0.7 {
                continue;
            }
            let v = t.vertices;
            let (cx, cz) = (
                (v[0][0] + v[1][0] + v[2][0]) / 3.0,
                (v[0][2] + v[1][2] + v[2][2]) / 3.0,
            );
            let d2 = (cx - px).powi(2) + (cz - pz).powi(2);
            if nearest.map(|(d, _)| d2 < d).unwrap_or(true) {
                // The plane is `n.x*x + n.y*y + n.z*z - d = 0`.
                let y = (t.plane.d - n[0] * px - n[2] * pz) / n[1];
                nearest = Some((d2, y));
            }
            let side = |a: [f32; 3], b: [f32; 3]| {
                (b[0] - a[0]) * (pz - a[2]) - (b[2] - a[2]) * (px - a[0])
            };
            let (s0, s1, s2) = (side(v[0], v[1]), side(v[1], v[2]), side(v[2], v[0]));
            let inside =
                (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0);
            if !inside {
                continue;
            }
            let y = (t.plane.d - n[0] * px - n[2] * pz) / n[1];
            if best.map(|m| y < m).unwrap_or(true) {
                best = Some(y);
            }
        }
    }
    best.or(nearest.map(|(_, y)| y))
}

/// Mean error of the `.ls` points (game frame) against the cells with a mesh: mean distance to the
/// nearest cell centre, in `E`.
pub fn ls_error(points: &[(f32, f32)], cells_2d: &[(f32, f32)]) -> f32 {
    if points.is_empty() || cells_2d.is_empty() {
        return 0.0;
    }
    let mut sum = 0.0f32;
    for (px, pz) in points {
        let d2 = cells_2d
            .iter()
            .map(|(cx, cz)| (px - cx).powi(2) + (pz - cz).powi(2))
            .fold(f32::MAX, f32::min);
        sum += d2.sqrt();
    }
    sum / points.len() as f32
}

/// Fits the `.ls` cameras to the track: finds the offset `(dx, dz)` that puts them closest to the
/// cells with a mesh. Returns `(dx, dz, error)`.
pub fn align_with_ls(
    points: &[(f32, f32)],
    cells_2d: &[(f32, f32)],
) -> Option<(f32, f32, f32)> {
    if points.is_empty() || cells_2d.is_empty() {
        return None;
    }
    let error = |dx: f32, dz: f32| -> f32 {
        let mut sum = 0.0f32;
        for (px, pz) in points {
            let (x, z) = (px + dx, pz + dz);
            let mut d2 = f32::MAX;
            for (cx, cz) in cells_2d {
                let d = (x - cx).powi(2) + (z - cz).powi(2);
                if d < d2 {
                    d2 = d;
                }
            }
            sum += d2.sqrt();
        }
        sum / points.len() as f32
    };
    let mut best = (0.0f32, 0.0f32, f32::MAX);
    let mut dx = -220.0f32;
    while dx <= 220.0 {
        let mut dz = -220.0f32;
        while dz <= 220.0 {
            let e = error(dx, dz);
            if e < best.2 {
                best = (dx, dz, e);
            }
            dz += 10.0;
        }
        dx += 10.0;
    }
    let (cx, cz) = (best.0, best.1);
    for i in -10..=10 {
        for j in -10..=10 {
            let (dx, dz) = (cx + i as f32, cz + j as f32);
            let e = error(dx, dz);
            if e < best.2 {
                best = (dx, dz, e);
            }
        }
    }
    Some(best)
}
impl Track {
    /// Whether a road triangle (normal up) contains `(x, z)` in plan.
    pub fn has_road_in_plan(&self, x: f32, z: f32) -> bool {
        self.cells.iter().any(|c| {
            c.triangles
                .iter()
                .any(|t| t.plane.normal[1].abs() > 0.7 && point_in_plane_triangle(t, x, z))
        })
    }

    /// Centre of the nearest road triangle to `(x, z)` in plan, within `radius` (in `E`): `([x, z],
    /// y)`.
    fn road_more_next(&self, x: f32, z: f32, radius: f32) -> Option<([f32; 2], f32)> {
        let mut best: Option<([f32; 2], f32, f32)> = None;
        for c in &self.cells {
            for t in &c.triangles {
                if t.plane.normal[1].abs() <= 0.7 {
                    continue;
                }
                let v = t.vertices;
                let (cx, cz) = (
                    (v[0][0] + v[1][0] + v[2][0]) / 3.0,
                    (v[0][2] + v[1][2] + v[2][2]) / 3.0,
                );
                let d = ((cx - x).powi(2) + (cz - z).powi(2)).sqrt();
                if d <= radius && best.map(|(_, _, md)| d < md).unwrap_or(true) {
                    best = Some(([cx, cz], (v[0][1] + v[1][1] + v[2][1]) / 3.0, d));
                }
            }
        }
        best.map(|(p, y, _)| (p, y))
    }

    /// A reference point of this track from its `.ls`: the script cameras (`CAMERA x y z ...`, `x =
    /// arg0/4096`, `z = arg2/4096`) with the height of the road below.
    ///
    /// **It is not the race start.** The original places the cars by the grid place
    /// (`FUN_00420fa0`/`FUN_00421470`, from the node table of the `.trk`), and so does the rewrite
    /// (`lm24-app` `Race::node_start`). This point serves the tools and as a provisional value in
    /// `main.rs`, which the grid replaces before the 1st step.
    pub fn ls_start(&self, path_ls: &Path) -> Option<Start> {
        let ls = lm24_data::ls::LevelScript::open(path_ls).ok()?;
        let points: Vec<(f32, f32)> = ls
            .commands
            .iter()
            .filter(|c| c.keyword.starts_with("CAMERA"))
            .filter_map(|c| {
                let x = c.args.first()?.parse::<f32>().ok()? / 4096.0;
                let z = c.args.get(2)?.parse::<f32>().ok()? / 4096.0;
                Some((x, z))
            })
            .collect();
        if points.is_empty() {
            return None;
        }
        let cells_2d: Vec<(f32, f32)> = self
            .cells
            .iter()
            .filter_map(|c| c.box_in_world())
            .map(|(mn, mx)| ((mn[0] + mx[0]) * 0.5, (mn[2] + mx[2]) * 0.5))
            .collect();
        // The `.ls` cameras are in the game frame, which is the track's: no offset.
        if cells_2d.is_empty() {
            return None;
        }
        let error = ls_error(&points, &cells_2d);
        let p0 = points[0];
        let p1 = points.get(1).copied()
            .unwrap_or((p0.0, p0.1 + 1.0));
        let (mut fx, mut fz) = (p1.0 - p0.0, p1.1 - p0.1);
        let n = (fx * fx + fz * fz).sqrt();
        if n > 1e-6 {
            fx /= n;
            fz /= n;
        } else {
            (fx, fz) = (0.0, 1.0);
        }
        // Road height at that point: among the horizontal ground triangles containing it in plan,
        // the lowest.
        let mut p0 = p0;
        let mut height = road_height(self, p0.0, p0.1);
        if !self.has_road_in_plan(p0.0, p0.1) {
            if let Some((new, y)) = self.road_more_next(p0.0, p0.1, 2.0) {
                p0 = (new[0], new[1]);
                height = Some(y);
            }
        }
        let (ax, az) = (p0.0 - fx * GRID_BEHIND, p0.1 - fz * GRID_BEHIND);
        if let Some((new, y)) = self.road_more_next(ax, az, 1.0) {
            p0 = (new[0], new[1]);
            height = Some(y);
        }
        let from_cell = self
            .cells
            .iter()
            .filter_map(|c| {
                c.box_in_world().map(|(mn, mx)| {
                    let (cx, cz) = ((mn[0] + mx[0]) * 0.5, (mn[2] + mx[2]) * 0.5);
                    ((cx - p0.0).powi(2) + (cz - p0.1).powi(2), mx[1])
                })
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, y)| y);
        let ground = height.or(from_cell)?;
        Some(Start {
            point: [p0.0, ground, p0.1],
            direction: [fx, fz],
            cameras: points.len(),
            error,
        })
    }
}

/// Whether `(x, z)` is inside a road triangle (normal up) in plan.
fn point_in_plane_triangle(t: &GroundTriangle, x: f32, z: f32) -> bool {
    let v = t.vertices;
    let side = |a: [f32; 3], b: [f32; 3]| (b[0] - a[0]) * (z - a[2]) - (b[2] - a[2]) * (x - a[0]);
    let (s0, s1, s2) = (side(v[0], v[1]), side(v[1], v[2]), side(v[2], v[0]));
    (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0)
}

/// An error building the world.
#[derive(Debug)]
pub enum ErrorWorld {
    /// The track's `.trk` did not open or parse.
    Trk {
        /// The path that was tried.
        path: PathBuf,
        /// The reader's error.
        source: TrkError,
    },
}

impl fmt::Display for ErrorWorld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorWorld::Trk { path, source } => {
                write!(f, "could not read the .trk {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ErrorWorld {}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::trk::{MeshFace, MeshFaceVertex};

    #[test]
    fn cell_regions_do_not_hide_own_region() {
        let root = Path::new(r"C:\Infogrames Games\Le Mans 24 Hours");
        let path = lm24_core::game_dir::data_dir(root).join("track02").join("track02.trk");
        let Ok(t) = TrkFile::open(&path) else {
            return;
        };
        let table = lm24_data::trk_nodes::Table::from_trk(&t).expect("the region table");
        let track = Track::from_trk(&t);
        let with_mesh: Vec<&Cell> = track.cells.iter().filter(|c| !c.faces.is_empty()).collect();
        assert_eq!(with_mesh.len(), 412);
        assert!(with_mesh.iter().all(|c| c.regions != 0), "every cell with a mesh has regions");
        let (mut verified, mut wrong) = (0, 0);
        for c in &with_mesh {
            let x = (c.origin[0] * UNITS_PER_WORLD) as i32;
            let z = (c.origin[2] * UNITS_PER_WORLD) as i32;
            for (i, r) in table.regions.iter().take(32).enumerate() {
                if r.boxes.iter().any(|b| x >= b.xmin && x <= b.xmax && z >= b.zmin && z <= b.zmax) {
                    verified += 1;
                    if c.regions & (1 << i) != 0 {
                        wrong += 1;
                    }
                }
            }
        }
        println!("checked {verified}, wrong {wrong}");
        assert!(verified > 300, "{verified}");
        assert_eq!(wrong, 0);
    }

    fn synthetic_mesh() -> CellMesh {
        let vertices = vec![[0i32, 4096, 0], [8192, 4096, 0], [0, 4096, 8192]];
        let face_vertices = (0..3)
            .map(|i| MeshFaceVertex {
                position: i,
                color_index: i as u16,
                uv: [0.1, 0.2, 0.3, 0.4],
            })
            .collect();
        CellMesh {
            record_offset: 0,
            start: 0,
            unknown0: 0x6000,
            vertex_count: 3,
            vertices,
            bounds: [0, 8192, 4096, 4096, 0, 8192],
            faces: vec![MeshFace {
                first: 0,
                plane: [0, 4096, 0, 4096],
                extra: [0, 1, 0, 0],
            }],
            face_vertices,
            face_list_gap: 0,
            objects: Vec::new(),
            field_before_face_vertices: None,
            bsp_root: None,
        }
    }

    fn record(line: u32, column: u32) -> CellRecord {
        CellRecord {
            offset: 0,
            name: lm24_data::trk::cell_label(column, line),
            col: column,
            row: line,
            payload: 0..0,
            regions: None,
        }
    }

    fn materials() -> Vec<RecordMaterial> {
        let mut a = [0u8; 0x1C];
        a[0x08..0x0A].copy_from_slice(&134u16.to_le_bytes());
        let mut b = [0u8; 0x1C];
        b[0x03] = 5;
        b[0x08..0x0A].copy_from_slice(&0xFFFFu16.to_le_bytes());
        vec![RecordMaterial { raw: a }, RecordMaterial { raw: b }]
    }

    #[test]
    fn cell_places_mesh_by_order_and_carries_plane_world() {
        let mesh = synthetic_mesh();
        let cel = mesh_cell(&record(2, 3), &mesh, GRID_STEP, &materials());

        assert_eq!(cel.origin, [4.0, 0.0, 6.0]);
        assert_eq!(cel.line, 2);
        assert_eq!(cel.column, 3);
        assert_eq!(cel.label, lm24_data::trk::cell_label(3, 2));
        assert_eq!(cel.column_coordinate, Some(0x6000));

        assert_eq!(cel.vertices[0], [4.0, 1.0, 6.0]);
        assert_eq!(cel.vertices[1], [6.0, 1.0, 6.0]);
        assert_eq!(cel.vertices[2], [4.0, 1.0, 8.0]);

        assert_eq!(cel.triangles.len(), 1);
        let t = &cel.triangles[0];
        assert_eq!(t.plane.normal, [0.0, 1.0, 0.0]);
        assert_eq!(t.plane.d, 1.0);
        assert_eq!(t.material, 1);
        assert_eq!(t.material_code, 5, "the +0x03 of the material record");
        assert_eq!(t.indices, [0, 1, 2]);
        assert!(t.plane.unit_normal());

        assert_eq!(cel.faces.len(), 1);
        let fd = &cel.faces[0];
        assert_eq!(fd.vertices, cel.triangles[0].vertices);
        assert_eq!(fd.uv, [[0.1, 0.2]; 3]);
        assert_eq!(fd.uv2, [[0.3, 0.4]; 3]);
        assert_eq!(fd.color, [0, 1, 2]);
        assert_eq!(
            fd.material, 1,
            "the raw `+0x10` of the face is 1 (the material record)"
        );
        assert_eq!(
            fd.material_code, 0,
            "the `+0x0D & 0x1F` of the face is zero"
        );
        assert!(!fd.wrap && !fd.nocull);

        let (min, max) = cel.box_in_world().expect("has a mesh");
        assert_eq!(min, [4.0, 1.0, 6.0]);
        assert_eq!(max, [6.0, 1.0, 8.0]);
    }

    #[test]
    fn one_fan_two_triangle_4_corner_face() {
        let mut mesh = synthetic_mesh();
        mesh.vertices.push([8192, 4096, 8192]);
        mesh.face_vertices.push(MeshFaceVertex {
            position: 3,
            color_index: 3,
            uv: [0.5, 0.6, 0.7, 0.8],
        });
        let cel = mesh_cell(&record(2, 3), &mesh, GRID_STEP, &materials());
        assert_eq!(cel.faces.len(), 2);
        assert_eq!(cel.faces[1].vertices[0], cel.faces[0].vertices[0]);
        assert_eq!(cel.faces[1].vertices[1], cel.faces[0].vertices[2]);
        assert_eq!(cel.faces[1].vertices[2], [6.0, 1.0, 8.0]);
        assert_eq!(cel.faces[1].uv[2], [0.5, 0.6]);
    }

    #[test]
    fn column_absolute_coordinate_translates_cell() {
        let mut mesh = synthetic_mesh();
        mesh.unknown0 = 3 * 0x2000 - 0x2800;
        let cel = mesh_cell(&record(2, 3), &mesh, GRID_STEP, &materials());
        assert_eq!(
            cel.origin,
            [4.0, 0.0, 3.5],
            "x from the row, z from the absolute field"
        );
        assert_eq!(cel.column_coordinate, Some(mesh.unknown0));
        assert_eq!(
            cell_origin_with_coordinate(2, 3, GRID_STEP, None),
            [4.0, 0.0, 6.0]
        );
    }

    #[test]
    fn wheel_contact_uses_face_plane_in_world() {
        let mesh = synthetic_mesh();
        let cel = mesh_cell(&record(2, 3), &mesh, GRID_STEP, &materials());
        let c = cel
            .contact([5.0, 3.0, 7.0], [5.0, -1.0, 7.0])
            .expect("there should be contact");
        assert!((c.point[1] - 1.0).abs() < 1e-5, "{:?}", c.point);
        assert!((c.point[0] - 5.0).abs() < 1e-5);
        assert!((c.point[2] - 7.0).abs() < 1e-5);
        assert_eq!(c.t_q12, 0x800);
        assert_eq!(c.material, 1);
        assert_eq!(c.face, 0);

        assert!(cel.contact([20.0, 3.0, 7.0], [20.0, -1.0, 7.0]).is_none());
    }

    #[test]
    fn track_finds_right_cell_in_contact() {
        let mesh = synthetic_mesh();
        let materials = materials();
        let mut cells = Vec::new();
        for line in 0..4u32 {
            for column in 0..5u32 {
                let mut cel = if line == 2 && column == 3 {
                    mesh_cell(&record(line, column), &mesh, GRID_STEP, &materials)
                } else {
                    Cell {
                        index: 0,
                        line,
                        column,
                        label: lm24_data::trk::cell_label(column, line),
                        origin: cell_origin(line, column, GRID_STEP),
                        vertices: Vec::new(),
                        triangles: Vec::new(),
                        faces: Vec::new(),
                        box_: [0; 6],
                        column_coordinate: None,
                        colors: CellColors::default(),
                        regions: 0,
                    }
                };
                cel.index = cells.len();
                cells.push(cel);
            }
        }
        assert_eq!(cells[13].line, 2);
        assert_eq!(cells[13].column, 3);

        let track = Track {
            name: "TRACKXX".into(),
            dims: (4, 5),
            this_step: GRID_STEP,
            displacement_z: 0.0,
            displacement_x: 0.0,
            cells,
            materials,
            panels: Vec::new(),
            normal: Vec::new(),
            resource_meshes: None,
        };

        let c = track
            .wheel_contact([5.0, 3.0, 7.0], [5.0, -1.0, 7.0])
            .expect("the contact should find cell (2,3)");
        assert_eq!(c.material, 1);
        let empty = Track {
            name: String::new(),
            dims: (0, 0),
            this_step: GRID_STEP,
            displacement_z: 0.0,
            displacement_x: 0.0,
            cells: Vec::new(),
            materials: Vec::new(),
            panels: Vec::new(),
            normal: Vec::new(),
            resource_meshes: None,
        };
        assert!(empty
            .wheel_contact([0.0, 1.0, 0.0], [0.0, -1.0, 0.0])
            .is_none());
    }

    #[test]
    fn texture_id_two_rules() {
        let mut a = [0u8; 0x1C];
        a[0x08..0x0A].copy_from_slice(&134u16.to_le_bytes());
        let mut b = [0u8; 0x1C];
        b[0x08..0x0A].copy_from_slice(&98u16.to_le_bytes());
        let mats = vec![RecordMaterial { raw: a }, RecordMaterial { raw: b }];

        assert_eq!(face_texture(&mats, 0), Some(35));
        assert_eq!(face_texture(&mats, 1), None, "id < 99 → does not resolve");
        assert_eq!(face_texture(&mats, 7), None, "index outside the table");

        assert_eq!(panel_texture(99), Some(0));
        assert_eq!(panel_texture(134), Some(35));
        assert_eq!(panel_texture(121), Some(22));
        assert_eq!(panel_texture(98), None, "below the engine minimum");

        assert_eq!(face_texture(&mats, 0), panel_texture(134));
        assert_eq!(face_texture(&mats, 134), None);
    }

    #[test]
    fn weather_without_files_is_empty() {
        let weather = Weather::from_install(Path::new(r"C:\missing-24h"), 0);
        assert_eq!(weather, Weather::empty());
    }

    #[test]
    fn one_empty_material_world_does_not_enter_in_panic() {
        let track = Track {
            name: String::new(),
            dims: (0, 0),
            this_step: GRID_STEP,
            displacement_z: 0.0,
            displacement_x: 0.0,
            cells: Vec::new(),
            materials: Vec::new(),
            panels: Vec::new(),
            normal: Vec::new(),
            resource_meshes: None,
        };
        assert_eq!(track.n_triangles(), 0);
        assert!(track.world_box().is_none());
        assert!(track.cell(0, 0).is_none());
        assert!(track.face_texture(0).is_none());
    }
}
