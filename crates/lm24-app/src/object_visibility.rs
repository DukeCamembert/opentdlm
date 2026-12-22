//! Visibility of a track object (`PrepareObjectModel` `0x45d620`, `FUN_00459c30`). Pure functions;
//! [`car_in_list`] says which cars `RaceRender` draws in this frame (`frame_binding::draw`).

/// Screen globals used by the box test (`FUN_00459c30`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingScreen {
    /// `0x6c9f60`
    pub near: f32,
    /// `0x6c9f80`
    pub far: f32,
    /// `0x6ee074`
    pub focal: f32,
    /// `0x6c9f58`
    pub center_x: f32,
    /// `0x6c9f5c`
    pub center_y: f32,
    /// `0x6c9f9c`
    pub esq: f32,
    /// `0x6ee070`
    pub dir: f32,
    /// `0x6ee080`
    pub top: f32,
    /// `0x6c9f50`
    pub low: f32,
}

/// `0x6c9f60`: the near plane (128.0).
pub const NEAR: f32 = 128.0;
/// `0x6c9f80 = 0x70678c << 13`, with `0x70678c = 17` (139264,0).
pub const FAR: f32 = (17 << 13) as f32;

/// The `0x6c9f80` for any `0x6fd7b8` (`0x70678c << 13`): [`FAR`] with the default; the *Max Draw
/// Distance* improvement takes it to the whole map ([`crate::race_drawing::whole_map_lod`]). Never
/// below [`FAR`]: in the normal game `0x6fd7b8` never goes below the default (only the debug menu
/// changes it), and an empty grid (tests, `lod` 0) must not cut every car.
pub fn far_for_lod(lod: i32) -> f32 {
    ((crate::race_drawing::lod_in_cells(lod) << 13) as f32).max(FAR)
}

impl DrawingScreen {
    /// The limits that `SetViewport` of `d3ddll` (`0x100036f0`) writes for the rectangle of the
    /// view.
    pub fn from_viewport([x, y, w, h]: [f32; 4], focal: f32) -> Self {
        DrawingScreen {
            near: NEAR,
            far: FAR,
            focal,
            center_x: w * 0.5 + x,
            center_y: h * 0.5 + y,
            esq: x,
            dir: (x + w) - 1.0,
            top: y,
            low: (y + h) - 1.0,
        }
    }
}

/// Does the car enter the list `0x6fd44c` in this frame? (`PrepareObjectModel` `0x45d620`): the
/// mesh box against the screen, the distance and the size of the list.
#[allow(clippy::too_many_arguments)]
pub fn car_in_list(
    camera: &crate::frame::Camera,
    pos: [i32; 3],
    orient: &[i16; 9],
    box_: [i16; 6],
    screen: &DrawingScreen,
    count: usize,
    cell_regions: Option<u32>,
    mask: u32,
) -> bool {
    if cell_regions.is_some_and(|r| r & mask != 0) {
        return false;
    }
    let lines = crate::branches::background_axes(&camera.axes);
    let p = pos.map(|v| v >> 6);
    let off = in_camera(camera, pos);
    let m = crate::frame::mat_mul_q12(&lines, orient);
    let d4 = box_codes(box_.map(i32::from), &m, off, screen);
    object_enters_in_list(
        d4,
        None,
        0,
        [camera.pos[0], camera.pos[2]],
        [p[0], p[2]],
        count,
    )
    .is_some()
}

/// The object centre (`pos` in Q6, the physics unit) in the camera frame (`camera.pos` in `u`):
/// the three products of `0x45d72b`/`0x45d75a`/`0x45d78c` in `PrepareObjectModel` (`0x45d620`);
/// `z` is `DAT_006fd790`, the depth.
pub fn in_camera(camera: &crate::frame::Camera, pos: [i32; 3]) -> [i32; 3] {
    let lines = crate::branches::background_axes(&camera.axes);
    let p = pos.map(|v| v >> 6);
    let d = [0, 1, 2].map(|i| p[i].wrapping_sub(camera.pos[i]) as f32);
    [0, 3, 6].map(|r| {
        let l = |k: usize| f32::from(lines[r + k]) / 4096.0;
        (l(2) * d[2] + l(1) * d[1] + l(0) * d[0]) as i32
    })
}

/// The object LOD (`model+0xe0`), as `PrepareObjectModel` (`0x45d620`) writes it in an object that
/// entered the visible list (with `+0xd4 & 0x40` it skips everything, `0x45d9eb`):
///
/// - outside the guard — `|camera − object| > 0x10000` in `x` (`0x45da3c`) or in `z` (`0x45da50`),
///   world axes — it keeps `previous`;
/// - otherwise the depth (`DAT_006fd790`, negative → 0, `0x45d9fd`) goes through the Car Detail
///   thresholds ([`lm24_engine::car::level_per_distance_with`], `0x45da84..0x45dae8`).
///
/// `pos` in Q6 (the physics one), `camera.pos` in `u`.
pub fn lod_level(
    camera: &crate::frame::Camera,
    pos: [i32; 3],
    thresholds: [f32; 3],
    previous: u32,
) -> u32 {
    let p = pos.map(|v| v >> 6);
    let guard = lm24_engine::car::LOD_GUARD as i32;
    let outside = |i: usize| camera.pos[i].wrapping_sub(p[i]).wrapping_abs() > guard;
    if outside(0) || outside(2) {
        return previous;
    }
    let z = in_camera(camera, pos)[2].max(0);
    lm24_engine::car::level_per_distance_with(z as f32, thresholds)
}

/// Does `DrawTrackTile` (`0x460fc0`) reach the flash draw (`0x4619c7`) in this cell?
pub fn cell_arrives_to_flash(
    camera: &crate::frame::Camera,
    pos: [i32; 3],
    mesh: &lm24_data::trk::CellMesh,
    screen: &DrawingScreen,
) -> bool {
    let m = crate::branches::background_axes(&camera.axes);
    let wheel = |v: [i32; 3]| -> [i32; 3] {
        [0, 3, 6].map(|r| {
            i32::from(m[r])
                .wrapping_mul(v[0])
                .wrapping_add(i32::from(m[r + 1]).wrapping_mul(v[1]))
                .wrapping_add(i32::from(m[r + 2]).wrapping_mul(v[2]))
                >> 12
        })
    };
    let off = wheel([0, 1, 2].map(|i| pos[i].wrapping_sub(camera.pos[i])));
    let d4 = box_codes(mesh.bounds.map(i32::from), &m, off, screen);
    if d4 & 0x40 != 0 {
        return false;
    }
    if d4 == 0 {
        return true;
    }
    // The vertex codes: when the box cuts the near plane only `0x10` counts (`0x461234..`),
    // otherwise the screen limits too.
    let codes: Vec<u32> = mesh
        .vertices
        .iter()
        .map(|&v| {
            let r = wheel(v);
            let c = [0, 1, 2].map(|i| r[i].wrapping_add(off[i]) as f32);
            if d4 & 0x10 != 0 {
                return if c[2] < screen.near { 0x10 } else { 0 };
            }
            let k = 1.0 / c[2] * screen.focal;
            let (sx, sy) = (k * c[0] + screen.center_x, screen.center_y - k * c[1]);
            let side = if sx < screen.esq {
                1
            } else if screen.dir < sx {
                2
            } else {
                0
            };
            let high = if sy < screen.top {
                4
            } else if screen.low < sy {
                8
            } else {
                0
            };
            side | high
        })
        .collect();
    some_visible_face(
        mesh,
        [0, 1, 2].map(|i| camera.pos[i].wrapping_sub(pos[i])),
        &codes,
    )
}

/// `FUN_00460e60` (returns 0 when there is one): a face turned to the camera (or with `+0xd &
/// 0x80`) with its vertices on screen.
fn some_visible_face(
    mesh: &lm24_data::trk::CellMesh,
    camera: [i32; 3],
    codes: &[u32],
) -> bool {
    mesh.faces.iter().enumerate().any(|(i, f)| {
        let [nx, ny, nz, d] = f.plane.map(i32::from);
        let side = nx
            .wrapping_mul(camera[0])
            .wrapping_add(ny.wrapping_mul(camera[1]))
            .wrapping_add(nz.wrapping_mul(camera[2]))
            >> 12;
        if !lm24_data::trk_fields::face_fields(f).nocull() && d <= side {
            return false;
        }
        // The end is the `+0x00` of the next record (in the last one, the total count).
        let end = mesh
            .faces
            .get(i + 1)
            .map_or(mesh.face_vertices.len(), |s| s.first);
        mesh
            .face_vertices
            .get(f.first..end)
            .unwrap_or_default()
            .iter()
            .fold(0x1f, |e, v| e & codes.get(v.position).copied().unwrap_or(0))
            == 0
    })
}

/// `FUN_00459c30`: codes of the 8 corners of the box `[x0,x1,y0,y1,z0,z1]`. `m` = 9 i16 of
/// `0x6fd762`.
pub fn box_codes(box_: [i32; 6], m: &[i16; 9], off: [i32; 3], screen: &DrawingScreen) -> u32 {
    let mut or_: u32 = 0;
    let mut e: u32 = 0x3f;
    let mm: [i32; 9] = std::array::from_fn(|i| m[i] as i32);
    for c in 0..8 {
        let x = box_[c & 1];
        let y = box_[2 + ((c >> 1) & 1)];
        let z = box_[4 + ((c >> 2) & 1)];
        let dot = |a: usize| -> i32 {
            mm[a]
                .wrapping_mul(x)
                .wrapping_add(mm[a + 1].wrapping_mul(y))
                .wrapping_add(mm[a + 2].wrapping_mul(z))
                >> 12
        };
        let xc = dot(0).wrapping_add(off[0]);
        let yc = dot(3).wrapping_add(off[1]);
        let zc = dot(6).wrapping_add(off[2]);
        let cod: u32 = if (zc as f32) < screen.near {
            0x10
        } else if (zc as f32) > screen.far {
            0x20
        } else {
            let zf = zc as f32;
            let sx = xc as f32 * screen.focal / zf + screen.center_x;
            let sy = screen.center_y - yc as f32 * screen.focal / zf;
            let mut k = 0;
            if sx < screen.esq {
                k |= 1;
            }
            if sx > screen.dir {
                k |= 2;
            }
            if sy < screen.top {
                k |= 4;
            }
            if sy > screen.low {
                k |= 8;
            }
            k
        };
        or_ |= cod;
        e &= cod;
    }
    if e != 0 {
        or_ |= 0x40;
    }
    or_ & !0x20
}

/// End of `PrepareObjectModel`: returns `Some(final d4)` if the object enters the list.
pub fn object_enters_in_list(
    flags_d4: u32,
    cell_region: Option<u32>,
    region_mask: u32,
    cam: [i32; 2],
    obj: [i32; 2],
    count: usize,
) -> Option<u32> {
    let mut d4 = flags_d4;
    if d4 & 0x40 == 0 {
        if let Some(r) = cell_region {
            if r & region_mask != 0 {
                d4 |= 0x40;
            }
        }
    }
    if d4 & 0x40 != 0 {
        return None;
    }
    let near = cam[0].wrapping_sub(obj[0]).unsigned_abs() < 0x10001
        && cam[1].wrapping_sub(obj[1]).unsigned_abs() < 0x10001;
    if near && count < 32 {
        Some(d4)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    fn screen() -> DrawingScreen {
        DrawingScreen {
            near: 10.0,
            far: 10000.0,
            focal: 320.0,
            center_x: 320.0,
            center_y: 240.0,
            esq: 0.0,
            dir: 640.0,
            top: 0.0,
            low: 480.0,
        }
    }

    #[test]
    fn viewport_limits_are_measured() {
        let e = DrawingScreen::from_viewport([0.0, 0.0, 800.0, 600.0], 640.0);
        assert_eq!((e.esq, e.dir, e.top, e.low), (0.0, 799.0, 0.0, 599.0));
        assert_eq!((e.center_x, e.center_y), (400.0, 300.0));
        assert_eq!((e.near, e.far), (128.0, 139_264.0));
        assert_eq!(far_for_lod(crate::drawing_binding::LOD_OMISSO), FAR);
        assert_eq!(far_for_lod(0), FAR, "the empty grid keeps the original's");
        assert_eq!(far_for_lod(100 * 5), (100 << 13) as f32);
    }

    #[test]
    fn car_behind_camera_does_not_enter_in_list() {
        let screen = DrawingScreen::from_viewport([0.0, 0.0, 640.0, 480.0], 512.0);
        let cam = crate::frame::Camera {
            axes: ID,
            ..Default::default()
        };
        let box_ = [-170, 170, -90, 90, -390, 390];
        let inside = |x: i32, z: i32| {
            car_in_list(&cam, [x << 6, 0, z << 6], &ID, box_, &screen, 0, None, 0)
        };
        assert!(inside(0, -3000), "ahead");
        assert!(!inside(0, 3000), "behind");
        assert!(!inside(9000, -3000), "beside");
        assert!(!inside(0, -0x10001), "too far");
        assert!(!car_in_list(&cam, [0, 0, -3000 << 6], &ID, box_, &screen, 32, None, 0), "full list");
    }

    /// The LOD from the depth, with the Car Detail thresholds, and the `0x10000` guard in `x`/`z`
    /// that keeps the previous level (`0x45da3c`/`0x45da50`).
    #[test]
    fn the_lod_comes_from_the_depth_and_the_guard_keeps_the_previous() {
        use lm24_engine::car::{thresholds_for_detail, LOD_HIGH_PRESET};
        // The camera looks at −Z: the depth of a car at `z = −d` is `d`.
        let cam = crate::frame::Camera {
            axes: ID,
            ..Default::default()
        };
        let at = |z: i32| [0, 0, z << 6];
        assert_eq!(in_camera(&cam, at(-3000))[2], 3000);
        let high = LOD_HIGH_PRESET;
        assert_eq!(lod_level(&cam, at(-8999), high, 3), 0);
        assert_eq!(lod_level(&cam, at(-9000), high, 3), 1);
        assert_eq!(lod_level(&cam, at(-12000), high, 3), 2);
        assert_eq!(lod_level(&cam, at(-15000), high, 0), 3);
        // The other Car Detail values only change the thresholds.
        assert_eq!(lod_level(&cam, at(-9000), thresholds_for_detail(0), 0), 2);
        assert_eq!(lod_level(&cam, at(-9000), thresholds_for_detail(1), 0), 2);
        // Behind the camera the depth is 0 (`0x45d9fd`).
        assert_eq!(lod_level(&cam, at(5000), high, 2), 0);
        // Outside the guard (16 u in x or z) the previous level stays; at exactly 16 u it still
        // computes.
        assert_eq!(lod_level(&cam, at(-0x10001), high, 1), 1);
        assert_eq!(lod_level(&cam, [0x10001 << 6, 0, -100 << 6], high, 2), 2);
        assert_eq!(lod_level(&cam, at(-0x10000), high, 1), 3);
    }

    fn wall(l: i32) -> lm24_data::trk::CellMesh {
        let fv = |position| lm24_data::trk::MeshFaceVertex {
            position,
            color_index: 0,
            uv: [0.0; 4],
        };
        let face = |first| lm24_data::trk::MeshFace {
            first,
            plane: [0, 0, -0x1000, 0],
            extra: [0; 4],
        };
        lm24_data::trk::CellMesh {
            record_offset: 0,
            start: 0,
            unknown0: 0,
            vertex_count: 4,
            vertices: vec![[-l, -l, 0], [l, -l, 0], [l, l, 0], [-l, l, 0]],
            bounds: [-l, l, -l, l, 0, 0].map(|v| v as i16),
            faces: vec![face(0), face(3)],
            face_vertices: [0, 1, 2, 0, 2, 3].map(fv).to_vec(),
            face_list_gap: 0,
            objects: Vec::new(),
            field_before_face_vertices: None,
            bsp_root: None,
        }
    }

    #[test]
    fn flash_only_spawns_in_cell_that_if_sees() {
        let screen = DrawingScreen::from_viewport([0.0, 0.0, 640.0, 480.0], 512.0);
        let cam = crate::frame::Camera {
            axes: ID,
            ..Default::default()
        };
        let inside = |m: &lm24_data::trk::CellMesh, x, z| cell_arrives_to_flash(&cam, [x, 0, z], m, &screen);
        let p = wall(1000);
        assert!(inside(&p, 0, -8000), "entirely on screen");
        assert!(!inside(&p, 0, 8000), "behind");
        assert!(!inside(&p, 20000, -8000), "beside");
        assert!(inside(&p, 5000, -8000), "cut and facing");
        let mut back = wall(1000);
        for f in &mut back.faces {
            f.plane[2] = 0x1000;
        }
        assert!(!inside(&back, 5000, -8000), "cut and facing away");
        assert!(inside(&back, 0, -8000), "entire: the original does not call FUN_00460e60");
        for f in &mut back.faces {
            f.extra[0] = 0x8000;
        }
        assert!(inside(&back, 5000, -8000), "no cull (+0xd & 0x80)");
    }

    #[test]
    fn box_front_inside_screen() {
        let c = [-10, 10, -10, 10, 90, 110];
        assert_eq!(box_codes(c, &ID, [0; 3], &screen()), 0);
    }

    #[test]
    fn box_all_left() {
        let c = [-5000, -4000, -10, 10, 90, 110];
        assert_eq!(box_codes(c, &ID, [0; 3], &screen()), 0x41);
    }

    #[test]
    fn box_behind() {
        let c = [-10, 10, -10, 10, -110, -90];
        assert_eq!(box_codes(c, &ID, [0; 3], &screen()), 0x50);
    }

    #[test]
    fn far_box_clears_bit_20() {
        let c = [-10, 10, -10, 10, 90, 20000];
        assert_eq!(box_codes(c, &ID, [0; 3], &screen()), 0);
        let c = [-10, 10, -10, 10, 20000, 30000];
        assert_eq!(box_codes(c, &ID, [0; 3], &screen()), 0x40);
    }

    #[test]
    fn box_with_offset() {
        let c = [-10, 10, -10, 10, -110, -90];
        assert_eq!(box_codes(c, &ID, [0, 0, 200], &screen()), 0);
    }

    #[test]
    fn cut_per_mask() {
        let c = [0, 0];
        assert_eq!(object_enters_in_list(0, Some(0b10), 0b10, c, c, 0), None);
        assert_eq!(object_enters_in_list(0, Some(0b01), 0b10, c, c, 0), Some(0));
        assert_eq!(object_enters_in_list(0, None, 0b10, c, c, 0), Some(0));
        assert_eq!(object_enters_in_list(0x40, None, 0, c, c, 0), None);
        assert_eq!(object_enters_in_list(0x10, None, 0, c, c, 0), Some(0x10));
    }

    #[test]
    fn limit_distance() {
        assert!(object_enters_in_list(0, None, 0, [0x10000, 0x10000], [0, 0], 0).is_some());
        assert!(object_enters_in_list(0, None, 0, [0x10001, 0], [0, 0], 0).is_none());
        assert!(object_enters_in_list(0, None, 0, [0, -0x10001], [0, 0], 0).is_none());
    }

    #[test]
    fn count_32_does_not_enter() {
        let c = [0, 0];
        assert!(object_enters_in_list(0, None, 0, c, c, 31).is_some());
        assert!(object_enters_in_list(0, None, 0, c, c, 32).is_none());
    }
}
