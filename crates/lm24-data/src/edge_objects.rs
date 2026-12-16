//! The trackside objects (signs/walls/barriers) ready to draw: the world position, the resolved
//! material (texture, colour, transparency mode) and the 4 corners of the panel.
//!
//! It continues [`crate::trk_objects`], which explains what the objects are (the `0x24`-byte
//! records inside the mesh of each cell). Here is how `FUN_00457810` draws them: billboards whose
//! corners are built in screen space from the camera matrix, with `K = 2048`.

use crate::trk::{CellRecord, RecordMaterial, TrkFile};
use crate::trk_objects::{index_material, walk_cell};

/// File units per world unit: the engine does `SAR 0xc` (`>> 12`).
pub const UNITS_PER_WORLD: f32 = 4096.0;

/// The grid step, in world units: `0x2000` = 2.0.
pub const GRID_STEP: f32 = 2.0;

/// `DAT_006ee074` = 2048.0: the projection scale (`screen = K/z × view + center`), written in
/// `FUN_0040ddc0`.
pub const PROJECTION_SCALE: f32 = 2048.0;

/// Byte `material + 7` = 0: opaque panel (drawn at once).
pub const OPAQUE_MODE: u8 = 0;

/// Byte `material + 7` = 1: `SetAlpha(1, 0xffffff80)` (the file's alpha is ignored; the engine
/// fixes `0x80`).
pub const ALPHA_MODE_80: u8 = 1;

/// A trackside panel ready to draw: the resolved material and the position already in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    /// The source cell: `[row, col]` (the order in the stream, not the name; see
    /// [`crate::trk::CellRecord`]).
    pub cell: [u32; 2],
    /// Where the cell is in the world (the grid corner, `y` axis = 0).
    pub cell_origin: [f32; 3],
    /// The position of the panel in the world: `cell_origin + local position`.
    pub position: [f32; 3],
    /// The position local to the cell (`+0x00/+0x02/+0x04` ÷ 4096).
    pub location_position: [f32; 3],
    /// The raw `i16` of the local position (what is in the file).
    pub position_raw_location: [i16; 3],
    /// The width (`+0x06` ÷ 4096). The engine applies it on screen (the horizontal side of the
    /// panel), not as a world length.
    pub width: f32,
    /// The height (`+0x08` ÷ 4096), a real length along the vertical axis of the world.
    pub height: f32,
    /// The UV rectangle `[u0, v0, u1, v1]` (`+0x10`, `+0x14`, `+0x18`, `+0x1C`).
    pub uv: [f32; 4],
    /// The raw `+0x20`: the material index (0-based) in the table of the `.trk`.
    pub material_index: i32,
    /// The engine's texture id (`material + 8`) = `99 + .tex node index`. `None` if the material
    /// index is not in the table.
    pub texture: Option<i32>,
    /// The 2nd texture (`material + 0x10`, `0xFFFF` = none). The panel drawing code does not use
    /// it.
    pub second_texture: Option<i32>,
    /// The material colour as the engine stores it (`color8` = `×4`). The panel drawing code does
    /// not use it.
    pub color: [u8; 3],
    /// The material colour as it is in the file (6 bits per channel).
    pub raw_color: [u8; 3],
    /// Byte `material + 7`: [`OPAQUE_MODE`] = opaque, [`ALPHA_MODE_80`] = `SetAlpha(1,
    /// 0xffffff80)`, the rest = `SetAlpha(2, 0xffffffff)`.
    pub transparency_mode: u8,
}

impl Board {
    /// Is the panel drawn at once (no transparency bucket)?
    pub fn opaque(&self) -> bool {
        self.transparency_mode == OPAQUE_MODE
    }

    /// The top of the panel in the world (`position + height` on the vertical axis).
    pub fn top(&self) -> [f32; 3] {
        [
            self.position[0],
            self.position[1] + self.height,
            self.position[2],
        ]
    }
}

/// Where cell `(row, col)` is in the world.
pub fn cell_origin(row: u32, col: u32) -> [f32; 3] {
    [
        GRID_STEP * row as f32,
        0.0,
        GRID_STEP * col as f32,
    ]
}

/// The absolute origin of the cell: the row by the grid, the column by the world coordinate of the
/// `.trk` (`i32` at `payload+0`, ÷ 4096).
pub fn cell_absolute_origin(bytes: &[u8], rec: &CellRecord) -> [f32; 3] {
    let mut o = cell_origin(rec.row, rec.col);
    let i = rec.payload.start;
    if let Some(b) = bytes.get(i..i + 4) {
        let c = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        o[2] = c as f32 / UNITS_PER_WORLD;
    }
    o
}

/// The panels of a set of cell records + the material table of the file (the core of [`boards`],
/// without a file).
pub fn cell_boards(
    bytes: &[u8],
    records: &[CellRecord],
    materials: &[RecordMaterial],
) -> Vec<Board> {
    let mut out = Vec::new();
    for rec in records {
        let Some(p) = walk_cell(bytes, rec) else {
            continue;
        };
        if p.objects.is_empty() {
            continue;
        }
        // The column comes from the absolute world coordinate of the `.trk` (the `i32` at `+0x00`
        // of the payload).
        let origin = cell_absolute_origin(bytes, rec);
        for o in &p.objects {
            let local = o.position();
            let material = index_material(o.material_index(), materials);
            let (texture, second_texture, color, raw_color, mode) = match material {
                Some(m) => {
                    let t = m.texture_id();
                    (
                        (t != 0xFFFF).then_some(t),
                        m.second_texture_id(),
                        m.color8(),
                        m.color(),
                        m.raw[0x07],
                    )
                }
                None => (None, None, [0, 0, 0], [0, 0, 0], 0),
            };
            out.push(Board {
                cell: [rec.row, rec.col],
                cell_origin: origin,
                position: [
                    origin[0] + local[0] as f32 / UNITS_PER_WORLD,
                    origin[1] + local[1] as f32 / UNITS_PER_WORLD,
                    origin[2] + local[2] as f32 / UNITS_PER_WORLD,
                ],
                location_position: [
                    local[0] as f32 / UNITS_PER_WORLD,
                    local[1] as f32 / UNITS_PER_WORLD,
                    local[2] as f32 / UNITS_PER_WORLD,
                ],
                position_raw_location: local,
                width: o.width() as f32 / UNITS_PER_WORLD,
                height: o.height() as f32 / UNITS_PER_WORLD,
                uv: o.uv(),
                material_index: o.material_index(),
                texture,
                second_texture,
                color,
                raw_color,
                transparency_mode: mode,
            });
        }
    }
    out
}

/// All the trackside panels of a `.trk`, with the world position and the material resolved.
pub fn boards(trk: &TrkFile) -> Vec<Board> {
    cell_boards(trk.bytes(), &trk.cell_records(), &trk.materials())
}

/// The camera frame the object drawing code uses. The three axes are the rows of the matrix at
/// `0x6fd43a` (as `f32`, unit length).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// `[right, top, front]`: the rows of the engine's matrix (unit length).
    pub axes: [[f32; 3]; 3],
    /// The camera position in the world (`DAT_006fd418/41c/420`).
    pub position: [f32; 3],
    /// The projection scale (`DAT_006ee074` = [`PROJECTION_SCALE`] in the engine).
    pub scale: f32,
    /// The centre of the screen in pixels (`_DAT_006c9f58`, `_DAT_006c9f5c`).
    pub center: [f32; 2],
}

impl Camera {
    /// A camera from a ready frame.
    pub fn new(
        right: [f32; 3],
        top: [f32; 3],
        front: [f32; 3],
        position: [f32; 3],
        scale: f32,
        center: [f32; 2],
    ) -> Self {
        Self {
            axes: [right, top, front],
            position,
            scale,
            center,
        }
    }

    /// The point in view space (what the engine keeps in `DAT_006fd788`, `78c`, `790` before
    /// projecting).
    pub fn view(&self, point: [f32; 3]) -> [f32; 3] {
        let d = [
            point[0] - self.position[0],
            point[1] - self.position[1],
            point[2] - self.position[2],
        ];
        let dot = |e: [f32; 3]| e[0] * d[0] + e[1] * d[1] + e[2] * d[2];
        [dot(self.axes[0]), dot(self.axes[1]), dot(self.axes[2])]
    }

    /// The projection in pixels (`y` down, like the engine) of a point already in view space.
    pub fn project(&self, view: [f32; 3]) -> [f32; 2] {
        let f = self.scale / view[2];
        [f * view[0] + self.center[0], self.center[1] - f * view[1]]
    }

    /// The inverse of [`Camera::view`]: from view space to the world (the matrix is orthonormal, so
    /// the transpose is the inverse).
    pub fn to_world(&self, view: [f32; 3]) -> [f32; 3] {
        let mut p = self.position;
        for (k, e) in self.axes.iter().enumerate() {
            for i in 0..3 {
                p[i] += e[i] * view[k];
            }
        }
        p
    }
}

/// One of the 4 corners of a panel, as the engine writes it to the vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    /// The position on screen (pixels, `y` down).
    pub screen: [f32; 2],
    /// The depth (the view `z`) used to project this corner. The engine stores `w = DAT_006c9f60 /
    /// z`.
    pub depth: f32,
    /// The UV of the corner (`[u, v]`).
    pub uv: [f32; 2],
}

/// The 4 corners of a panel on screen, exactly as `FUN_00457810` builds them.
pub fn corners(q: &Board, cam: &Camera) -> [Corner; 4] {
    let base = cam.view(q.position);
    let top = cam.view(q.top());
    let sb = cam.project(base);
    let st = cam.project(top);

    // The shift of the width, on screen: the engine uses the y component of the "top" row for `x`
    // and that of the "right" row for `y`.
    let dy_top = cam.axes[1][1];
    let dy_right = cam.axes[0][1];
    let (dxb, dyb) = (
        cam.scale / base[2] * (dy_top * q.width),
        cam.scale / base[2] * (dy_right * q.width),
    );
    let (dxt, dyt) = (
        cam.scale / top[2] * (dy_top * q.width),
        cam.scale / top[2] * (dy_right * q.width),
    );

    let [u0, v0, u1, v1] = q.uv;
    [
        Corner {
            screen: [sb[0] + dxb, sb[1] + dyb],
            depth: base[2],
            uv: [u1, v1],
        },
        Corner {
            screen: [sb[0] - dxb, sb[1] - dyb],
            depth: base[2],
            uv: [u0, v1],
        },
        Corner {
            screen: [st[0] - dxt, st[1] - dyt],
            depth: top[2],
            uv: [u0, v0],
        },
        Corner {
            screen: [st[0] + dxt, st[1] + dyt],
            depth: top[2],
            uv: [u1, v0],
        },
    ]
}

/// The same 4 corners, but in the world: what a 3D engine can draw as a real quad.
pub fn corners_in_world(q: &Board, cam: &Camera) -> [[f32; 3]; 4] {
    let mut out = [[0.0f32; 3]; 4];
    for (i, c) in corners(q, cam).into_iter().enumerate() {
        let z = c.depth;
        let x = (c.screen[0] - cam.center[0]) * z / cam.scale;
        let y = (cam.center[1] - c.screen[1]) * z / cam.scale;
        out[i] = cam.to_world([x, y, z]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trk::{CellRecord, RecordMaterial, RECORD_MATERIAL_LEN};
    use crate::trk_objects::{
        MESH_TRAILING_SUFFIX, OBJECT_RECORD_LEN, OBJ_HEIGHT_OFF, OBJ_INDEX_MATERIAL_OFF,
        OBJ_POS_X_OFF, OBJ_POS_Y_OFF, OBJ_POS_Z_OFF, OBJ_UV_U0_OFF, OBJ_UV_U1_OFF, OBJ_UV_V0_OFF,
        OBJ_UV_V1_OFF, OBJ_WIDTH_OFF,
    };

    fn u32v(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    fn synthetic_cell() -> (Vec<u8>, CellRecord) {
        let mut b: Vec<u8> = Vec::new();
        let ini = b.len();
        b.extend_from_slice(&u32v(0x6000));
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
        o1[OBJ_POS_X_OFF..OBJ_POS_X_OFF + 2].copy_from_slice(&4096i16.to_le_bytes());
        o1[OBJ_POS_Y_OFF..OBJ_POS_Y_OFF + 2].copy_from_slice(&(-2048i16).to_le_bytes());
        o1[OBJ_POS_Z_OFF..OBJ_POS_Z_OFF + 2].copy_from_slice(&8192i16.to_le_bytes());
        o1[OBJ_WIDTH_OFF..OBJ_WIDTH_OFF + 2].copy_from_slice(&409i16.to_le_bytes()); // 0,0998
        o1[OBJ_HEIGHT_OFF..OBJ_HEIGHT_OFF + 2].copy_from_slice(&2048i16.to_le_bytes()); // 0,5
        o1[OBJ_UV_U0_OFF..OBJ_UV_U0_OFF + 4].copy_from_slice(&0.25f32.to_le_bytes());
        o1[OBJ_UV_V0_OFF..OBJ_UV_V0_OFF + 4].copy_from_slice(&0.125f32.to_le_bytes());
        o1[OBJ_UV_U1_OFF..OBJ_UV_U1_OFF + 4].copy_from_slice(&0.875f32.to_le_bytes());
        o1[OBJ_UV_V1_OFF..OBJ_UV_V1_OFF + 4].copy_from_slice(&0.625f32.to_le_bytes());
        o1[OBJ_INDEX_MATERIAL_OFF..OBJ_INDEX_MATERIAL_OFF + 4].copy_from_slice(&u32v(1));
        b.extend_from_slice(&o1);
        let mut o2 = o1;
        o2[OBJ_INDEX_MATERIAL_OFF..OBJ_INDEX_MATERIAL_OFF + 4].copy_from_slice(&u32v(9));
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
            name: "Z3-X2-T".into(),
            col: 3,
            row: 2,
            payload: ini..end + MESH_TRAILING_SUFFIX,
            regions: None,
        };
        (b, rec)
    }

    fn synthetic_materials() -> Vec<RecordMaterial> {
        let mut a = [0u8; RECORD_MATERIAL_LEN];
        a[0x00] = 4; // 6 bits → ×4 = 16
        a[0x01] = 8;
        a[0x02] = 12;
        a[0x07] = 0;
        a[0x08..0x0A].copy_from_slice(&134u16.to_le_bytes());
        a[0x10..0x12].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let mut b = a;
        b[0x07] = 1;
        b[0x08..0x0A].copy_from_slice(&140u16.to_le_bytes());
        b[0x10..0x12].copy_from_slice(&121u16.to_le_bytes());
        vec![RecordMaterial { raw: a }, RecordMaterial { raw: b }]
    }

    #[test]
    fn panel_column_follows_trk_absolute_coordinate() {
        let (mut b, rec) = synthetic_cell();
        b[0..4].copy_from_slice(&u32v(0x6000 - 0x5000));
        let qs = cell_boards(&b, std::slice::from_ref(&rec), &synthetic_materials());
        assert_eq!(qs[0].cell_origin, [4.0, 0.0, 1.0]);
        assert_eq!(qs[0].position, [5.0, -0.5, 3.0]);
    }

    #[test]
    fn synthetic_cell_gives_world_position_and_material() {
        let (b, rec) = synthetic_cell();
        let qs = cell_boards(&b, std::slice::from_ref(&rec), &synthetic_materials());
        assert_eq!(qs.len(), 2, "one panel per object (even without a material)");

        let q = &qs[0];
        assert_eq!(q.cell, [2, 3]);
        assert_eq!(q.cell_origin, [4.0, 0.0, 6.0]);
        assert_eq!(q.position_raw_location, [4096, -2048, 8192]);
        assert_eq!(q.location_position, [1.0, -0.5, 2.0]);
        assert_eq!(q.position, [5.0, -0.5, 8.0]);
        assert_eq!(q.top(), [5.0, 0.0, 8.0]);
        assert!((q.width - 409.0 / 4096.0).abs() < 1e-6);
        assert!((q.height - 0.5).abs() < 1e-6);
        assert_eq!(q.uv, [0.25, 0.125, 0.875, 0.625]);

        assert_eq!(q.material_index, 1);
        assert_eq!(q.texture, Some(140));
        assert_eq!(q.second_texture, Some(121));
        assert_eq!(q.transparency_mode, 1);
        assert!(!q.opaque());
        assert_eq!(q.color, [16, 32, 48]); // 6 bits × 4
        assert_eq!(q.raw_color, [4, 8, 12]);

        let q2 = &qs[1];
        assert_eq!(q2.material_index, 9);
        assert_eq!(q2.texture, None);
        assert_eq!(q2.second_texture, None);
        assert!(q2.opaque());
    }

    #[test]
    fn the_cell_origin_follows_the_grid_step() {
        assert_eq!(cell_origin(0, 0), [0.0, 0.0, 0.0]);
        assert_eq!(cell_origin(3, 5), [6.0, 0.0, 10.0]);
    }

    fn identity_camera() -> Camera {
        Camera::new(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0],
            PROJECTION_SCALE,
            [320.0, 240.0],
        )
    }

    fn test_board(position: [f32; 3]) -> Board {
        Board {
            cell: [0, 0],
            cell_origin: [0.0, 0.0, 0.0],
            position,
            location_position: position,
            position_raw_location: [0, 0, 0],
            width: 1.0,
            height: 2.0,
            uv: [0.1, 0.2, 0.9, 0.8],
            material_index: 0,
            texture: Some(134),
            second_texture: None,
            color: [16, 32, 48],
            raw_color: [4, 8, 12],
            transparency_mode: OPAQUE_MODE,
        }
    }

    #[test]
    fn an_identity_camera_gives_an_orthogonal_rectangle() {
        let cam = identity_camera();
        let q = test_board([0.0, 0.0, 4.0]);
        let c = corners(&q, &cam);

        assert_eq!(c[0].depth, 4.0);
        assert_eq!(c[2].depth, 4.0);
        assert!((c[0].screen[0] - (320.0 + 512.0)).abs() < 1e-3, "{:?}", c[0]);
        assert!((c[0].screen[1] - 240.0).abs() < 1e-3);
        assert!((c[1].screen[0] - (320.0 - 512.0)).abs() < 1e-3);
        assert!((c[1].screen[1] - 240.0).abs() < 1e-3);
        assert!((c[2].screen[0] - (-192.0)).abs() < 1e-3);
        assert!((c[2].screen[1] - (-784.0)).abs() < 1e-3, "{:?}", c[2]);
        assert!((c[3].screen[0] - 832.0).abs() < 1e-3);
        assert!((c[3].screen[1] - (-784.0)).abs() < 1e-3);

        let side_w = [c[1].screen[0] - c[0].screen[0], c[1].screen[1] - c[0].screen[1]];
        let side_h = [c[3].screen[0] - c[0].screen[0], c[3].screen[1] - c[0].screen[1]];
        let norm = |l: [f32; 2]| (l[0] * l[0] + l[1] * l[1]).sqrt();
        assert!((side_w[0] * side_h[0] + side_w[1] * side_h[1]).abs() < 1e-3);
        assert!((norm(side_w) - 1024.0).abs() < 1e-3, "{:?}", norm(side_w));
        assert!((norm(side_h) - 1024.0).abs() < 1e-3, "{:?}", norm(side_h));

        assert_eq!(c[0].uv, [0.9, 0.8]);
        assert_eq!(c[1].uv, [0.1, 0.8]);
        assert_eq!(c[2].uv, [0.1, 0.2]);
        assert_eq!(c[3].uv, [0.9, 0.2]);
    }

    #[test]
    fn pitched_camera_trapezoid_gives_horizontal_with_edges() {
        let (s, c) = (0.5f32, (1.0f32 - 0.25f32).sqrt()); // pitch of 30°
        let cam = Camera::new(
            [1.0, 0.0, 0.0],
            [0.0, c, -s],
            [0.0, s, c],
            [0.0, 0.0, 0.0],
            PROJECTION_SCALE,
            [320.0, 240.0],
        );
        let q = test_board([0.0, 4.0 * s, 4.0 * c]);
        let zb = cam.view(q.position)[2];
        let zt = cam.view(q.top())[2];
        assert!((zb - 4.0).abs() < 1e-3);
        assert!(
            (zt - (4.0 + 2.0 * s)).abs() < 1e-3,
            "the top is further away"
        );
        let p = corners(&q, &cam);
        let side_w = [p[1].screen[0] - p[0].screen[0], p[1].screen[1] - p[0].screen[1]];
        let side_w_top = [p[3].screen[0] - p[2].screen[0], p[3].screen[1] - p[2].screen[1]];
        let norm = |l: [f32; 2]| (l[0] * l[0] + l[1] * l[1]).sqrt();
        let k_z = PROJECTION_SCALE;
        assert!(side_w[1].abs() < 1e-3, "{side_w:?}");
        assert!(side_w_top[1].abs() < 1e-3, "{side_w_top:?}");
        assert!(
            (norm(side_w) - 2.0 * q.width * k_z / zb * c).abs() < 1e-2,
            "{}",
            norm(side_w)
        );
        assert!(
            (norm(side_w_top) - 2.0 * q.width * k_z / zt * c).abs() < 1e-2,
            "{}",
            norm(side_w_top)
        );
        assert!(
            (norm(side_w_top) / norm(side_w) - zb / zt).abs() < 1e-3,
            "the ratio of the sides is not zb/zt"
        );
    }

    #[test]
    fn the_world_corners_are_the_vertical_rectangle_of_the_panel() {
        let cam = identity_camera();
        let q = test_board([0.0, 0.0, 4.0]);
        let w = corners_in_world(&q, &cam);
        let near =
            |a: [f32; 3], b: [f32; 3]| a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-3);
        assert!(near(w[0], [1.0, 0.0, 4.0]), "{:?}", w[0]);
        assert!(near(w[1], [-1.0, 0.0, 4.0]), "{:?}", w[1]);
        assert!(near(w[2], [-1.0, 2.0, 4.0]), "{:?}", w[2]);
        assert!(near(w[3], [1.0, 2.0, 4.0]), "{:?}", w[3]);
    }
}
