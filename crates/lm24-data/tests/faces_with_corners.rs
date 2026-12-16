//! `BodyMesh::faces_with_corners`: the 4th corner of the body faces (the original's triangle fan).
//! The synthetic tests do not need the game; the real-file one is skipped without it.

use std::path::PathBuf;

use lm24_data::lmcars::{scan_car_sections, CarSectionKind};
use lm24_data::lmcars_body::{parse_body, parse_car_body, BodyFace, BodyFaceVertex, BodyMesh};

fn face(first: i32) -> BodyFace {
    BodyFace {
        first,
        plane: [0, 4096, 0, 0],
        extra: [0, 0],
    }
}

fn corner(position: u32) -> BodyFaceVertex {
    BodyFaceVertex {
        raw: position,
        uv: [position as f32, 0.0, 0.0, 0.0],
    }
}

fn mesh(faces: Vec<BodyFace>, corners: &[u32]) -> BodyMesh {
    BodyMesh {
        start: 0,
        end: 0,
        pre: [0; 8],
        vertices: (0..5).map(|i| [i * 8, 0, 0]).collect(),
        bounds: [0; 6],
        faces,
        objects: Vec::new(),
        list8: Vec::new(),
        face_vertices: corners.iter().map(|p| corner(*p)).collect(),
        colors: Vec::new(),
        color_groups: Vec::new(),
        c4c: Vec::new(),
        tail_u32: [0; 2],
        rest_counts: [0; 5],
        tail_shorts: [0; 15],
    }
}

#[test]
fn last_face_uses_list_end_and_from_two_triangles() {
    let m = mesh(vec![face(0), face(3)], &[0, 1, 2, 0, 1, 2, 3]);
    let f = m.faces_with_corners();
    assert_eq!(f.len(), 2);
    assert!(f[0].second.is_none());
    let s = f[1].second.expect("4 corners");
    assert_eq!(f[1].triangle.uvs.map(|u| u[0]), [0.0, 1.0, 2.0]);
    assert_eq!(s.uvs.map(|u| u[0]), [0.0, 2.0, 3.0]);
    assert_eq!(s.index, f[1].triangle.index);
}

#[test]
fn quarter_invalid_corner_leaves_triangle() {
    let m = mesh(vec![face(0)], &[0, 1, 2, 99]);
    let f = m.faces_with_corners();
    assert_eq!(f.len(), 1);
    assert!(f[0].second.is_none());
}

#[test]
fn one_from_first_three_invalid_corners_skips_face() {
    let m = mesh(vec![face(0)], &[0, 99, 2, 3]);
    assert!(m.faces_with_corners().is_empty());
}

#[test]
fn count_stays_between_3_and_4_and_same_first_does_not_burst() {
    let m = mesh(vec![face(0)], &[0, 1, 2, 3, 4]);
    let f = m.faces_with_corners();
    assert_eq!(f.len(), 1);
    assert!(f[0].second.is_some());

    let m = mesh(
        vec![face(0), face(0), face(-1), face(3)],
        &[0, 1, 2, 3, 4, 1],
    );
    let f = m.faces_with_corners();
    assert_eq!(f.len(), 3);
    assert_eq!(f.len() + 1, m.triangles().len() + 1);
}

#[test]
fn one_face_per_item_how_triangles() {
    let m = mesh(vec![face(0), face(4), face(-1)], &[0, 1, 2, 3, 1, 2, 3]);
    assert_eq!(m.faces_with_corners().len(), m.triangles().len());
    for (a, b) in m.faces_with_corners().iter().zip(m.triangles()) {
        assert_eq!(a.triangle, b);
    }
}

fn lmcars_trk() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let p = root.join("Data/lmcars/lmcars.trk");
    p.is_file().then_some(p)
}

#[test]
fn the_49_cars_has_4_corner_7838_faces_in_51350() {
    let Some(path) = lmcars_trk() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let (mut faces, mut quads) = (0usize, 0usize);
    let mut by_car = Vec::new();
    for s in scan_car_sections(&b)
        .iter()
        .filter(|s| s.kind == CarSectionKind::Body)
    {
        let rec = parse_body(&b, s.name_offset, s.data_end).expect("BODY");
        let (_, mesh) = parse_car_body(&b, &rec).expect("mesh");
        let fs = mesh.faces_with_corners();
        let q = fs.iter().filter(|f| f.second.is_some()).count();
        assert_eq!(fs.len(), mesh.triangles().len(), "{}", s.name);
        assert_eq!(
            mesh.face_vertices.len(),
            3 * fs.len() + q,
            "{}: sum of the corners",
            s.name
        );
        by_car.push((fs.len(), q));
        faces += fs.len();
        quads += q;
    }
    assert_eq!((faces, quads), (51_350, 7_838));
    assert!(
        by_car.contains(&(1_083, 171)),
        "LMCAR03 (171 of 1083) did not show up"
    );
}
