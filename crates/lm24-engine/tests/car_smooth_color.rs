//! Colour of the smooth groups (`c52` = `object+0xb4`) against the real `lmcars.trk`. Skipped
//! without a game installation.
//!
//! In the 49 cars `c52` has 3..=13 groups and every textured face has its colour index covered by
//! one of them. In the LOD 0 strip of `LMCAR02` there are 186 textured faces, 175 smooth
//! `(56,0,38)` ones and 94 white ones.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lm24_engine::car::{Car, MaterialClass};

fn root() -> Option<PathBuf> {
    let root = lm24_core::game_dir::root();
    lm24_core::game_dir::exists(&root).then_some(root)
}

fn skip() -> bool {
    if root().is_none() {
        eprintln!("[skip] no game installation");
        return true;
    }
    false
}

fn cars() -> Option<Vec<Car>> {
    let root = root()?;
    let b = std::fs::read(lm24_core::game_dir::cars_trk(&root)).ok()?;
    Some(
        Car::names(&b)
            .iter()
            .map(|name| Car::from_bytes(&b, name).unwrap_or_else(|e| panic!("{name}: {e}")))
            .collect(),
    )
}

fn color_index(c: &Car, f: &lm24_data::lmcars_body::BodyFace) -> u16 {
    c.mesh.face_vertices[f.first.max(0) as usize].color_index()
}

fn class(f: &lm24_data::lmcars_body::BodyFace) -> MaterialClass {
    MaterialClass::from_code(f.code())
}

fn strip_histogram(c: &Car) -> BTreeMap<(String, [u8; 3]), usize> {
    let (from, until) = c.lod_strip(0);
    let mut h: BTreeMap<(String, [u8; 3]), usize> = BTreeMap::new();
    for f in &c.mesh.faces[from..until] {
        let cls = class(f);
        let color = if cls == MaterialClass::Smooth {
            c.index_color(color_index(c, f))
        } else {
            [0, 0, 0]
        };
        *h.entry((format!("{cls:?}"), color)).or_insert(0) += 1;
    }
    h
}

#[test]
fn the_49_cars_has_3_13_groups_and_all_textured_and_covered() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    assert_eq!(cars.len(), 49, "cars (LMCARnn sections)");

    let mut min = usize::MAX;
    let mut max = 0usize;
    let mut textured = 0usize;
    let mut without_coverage = 0usize;
    for c in &cars {
        let groups = &c.mesh.color_groups;
        min = min.min(groups.len());
        max = max.max(groups.len());
        assert!(
            (3..=13).contains(&groups.len()),
            "{}: c52 = {} (expected 3..=13)",
            c.name,
            groups.len()
        );
        for f in &c.mesh.faces {
            if class(f) != MaterialClass::Textured {
                continue;
            }
            textured += 1;
            let idx = color_index(c, f);
            if !groups.iter().any(|g| g.indices.contains(&idx)) {
                without_coverage += 1;
                eprintln!("{}: face {} index {idx} outside all groups", c.name, f.index());
            }
        }
    }
    eprintln!("c52: {min}..={max} groups; textured: {textured}; not covered: {without_coverage}");
    assert_eq!(min, 3, "the minimum over the 49 cars is 3 groups");
    assert_eq!(max, 13, "the maximum over the 49 cars is 13 groups");
    assert_eq!(without_coverage, 0, "every textured face is in a group");
    assert!(textured > 20_000, "textured faces: {textured}");
}

#[test]
fn the_186_textured_175_purple_lmcar02_is_94_white() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars
        .iter()
        .find(|c| c.name == "LMCAR02")
        .expect("LMCAR02");

    let (from, until) = c.lod_strip(0);
    assert_eq!((from, until), (602, 1057), "the LOD 0 strip of LMCAR02");
    assert_eq!(until - from, 455, "faces in the strip");

    let groups: Vec<[u8; 3]> = c.mesh.color_groups.iter().map(|g| g.color).collect();
    assert_eq!(
        groups,
        vec![[255, 255, 255], [56, 0, 38], [51, 51, 51]],
        "the c52 groups of LMCAR02"
    );

    let h = strip_histogram(c);
    assert_eq!(h.get(&("Textured".into(), [0, 0, 0])), Some(&186));
    assert_eq!(h.get(&("Smooth".into(), [56, 0, 38])), Some(&175));
    assert_eq!(h.get(&("Smooth".into(), [255, 255, 255])), Some(&94));
    assert_eq!(
        h.get(&("Smooth".into(), [0, 0, 0])),
        None,
        "0 black smooth faces in the strip"
    );
    assert_eq!(h.values().sum::<usize>(), 455);
    eprintln!("LMCAR02 strip [602,1057): {h:?}");
}

#[test]
fn the_397_textured_lmcar01_and_smooth_outside_groups() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars
        .iter()
        .find(|c| c.name == "LMCAR01")
        .expect("LMCAR01");

    let (from, until) = c.lod_strip(0);
    assert_eq!((from, until), (596, 1080), "the LOD 0 strip of LMCAR01");
    assert_eq!(until - from, 484, "faces in the strip");

    let h = strip_histogram(c);
    assert_eq!(h.get(&("Textured".into(), [0, 0, 0])), Some(&397));
    assert_eq!(h.get(&("Smooth".into(), [255, 255, 255])), Some(&7));
    assert_eq!(h.get(&("Smooth".into(), [69, 70, 70])), Some(&2));
    assert_eq!(h.get(&("Smooth".into(), [222, 82, 0])), Some(&1));
    assert_eq!(h.get(&("Smooth".into(), [0, 0, 0])), Some(&77));
    assert_eq!(h.values().sum::<usize>(), 484);

    let black: Vec<u16> = c.mesh.faces[from..until]
        .iter()
        .filter(|f| class(f) == MaterialClass::Smooth)
        .filter(|f| c.index_color(color_index(c, f)) == [0, 0, 0])
        .map(|f| color_index(c, f))
        .collect();
    assert_eq!(black.len(), 77);
    assert!(black.iter().all(|i| *i == 866), "indices of the black ones: {black:?}");
    eprintln!("LMCAR01 strip [596,1080): {h:?}");
}
