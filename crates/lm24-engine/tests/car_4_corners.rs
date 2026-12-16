//! The fourth corner in the built car: `geometry()` keeps 1 item per face (the LOD indexes faces)
//! and `second` marks the 4-corner ones. Skipped without a game installation.

use lm24_engine::car::Car;

fn cars() -> Option<Vec<Car>> {
    let root = lm24_core::game_dir::root();
    if !lm24_core::game_dir::exists(&root) {
        eprintln!("[skip] no game installation");
        return None;
    }
    let b = std::fs::read(lm24_core::game_dir::cars_trk(&root)).ok()?;
    Some(
        Car::names(&b)
            .iter()
            .map(|n| Car::from_bytes(&b, n).unwrap_or_else(|e| panic!("{n}: {e}")))
            .collect(),
    )
}

#[test]
fn geometry_has_one_input_per_strip_face_and_second_count_quads() {
    let Some(cars) = cars() else { return };
    for c in &cars {
        let (from, until) = c.lod_strip(0);
        let geo = c.geometry();
        assert_eq!(geo.len(), until - from, "{}: geometry vs LOD 0 strip", c.name);
        let expected = c
            .mesh
            .faces_with_corners()
            .iter()
            .skip(from)
            .take(until - from)
            .filter(|f| f.second.is_some())
            .count();
        let real = geo.iter().filter(|f| f.second.is_some()).count();
        assert_eq!(real, expected, "{}: 4-corner faces in the strip", c.name);
        assert_eq!(c.triangles().len(), c.mesh.faces_with_corners().len());
    }
}

#[test]
fn lod_does_not_slide() {
    let Some(cars) = cars() else { return };
    let c = cars.iter().find(|c| c.name == "LMCAR02").expect("LMCAR02");
    assert_eq!(c.lod_strip(0), (602, 1057));
    let c = cars.iter().find(|c| c.name == "LMCAR01").expect("LMCAR01");
    assert_eq!(c.lod_strip(0), (596, 1080));
}
