//! The scene light and the default `c52` flow. Tests with `lmcars.trk` are skipped without a game
//! installation.

use std::collections::BTreeMap;

use lm24_engine::car::{
    sun_direction, light_per_normal, Car, MaterialClass, MatrixQ12, InWorld, SCENE_LIGHT,
};
use lm24_engine::render::{smooth_color, SmoothColor};

const WHITE: [u8; 3] = [255, 255, 255];
const PIN_SUN: [i32; 3] = [0, 3000, 0];

fn root() -> Option<std::path::PathBuf> {
    let root = lm24_core::game_dir::root();
    lm24_core::game_dir::exists(&root).then_some(root)
}

fn cars() -> Option<Vec<Car>> {
    let root = root()?;
    let b = std::fs::read(lm24_core::game_dir::cars_trk(&root)).ok()?;
    Some(
        Car::names(&b)
            .iter()
            .filter_map(|name| Car::from_bytes(&b, name).ok())
            .collect(),
    )
}

fn sun_matrix() -> MatrixQ12 {
    Car::matrix_to_sun(&InWorld::standing([0.0; 3]), PIN_SUN)
}

fn summary(c: &Car) -> (usize, usize, usize, Vec<u16>) {
    let t = c.color_table(&sun_matrix(), &SCENE_LIGHT);
    let (from, until) = c.lod_strip(0);
    let (mut smooth, mut change, mut black) = (0usize, 0usize, 0usize);
    let mut black_indices: Vec<u16> = Vec::new();
    for f in &c.mesh.faces[from..until] {
        if MaterialClass::from_code(f.code()) != MaterialClass::Smooth {
            continue;
        }
        smooth += 1;
        let idx = c.mesh.face_vertices[f.first.max(0) as usize].color_index();
        let old = c.index_color(idx);
        let new = t.get(idx as usize).copied().unwrap_or([0, 0, 0]);
        if old != new {
            change += 1;
        }
        if new == [0, 0, 0] {
            black += 1;
            if !black_indices.contains(&idx) {
                black_indices.push(idx);
            }
        }
    }
    black_indices.sort_unstable();
    (smooth, change, black, black_indices)
}


#[test]
fn flow_and_behavior_per_default() {
    assert_eq!(smooth_color(None), SmoothColor::Flow);
    assert_eq!(smooth_color(Some("normal")), SmoothColor::Flow);
    assert_eq!(smooth_color(Some("garbage")), SmoothColor::Flow);
    assert_eq!(smooth_color(Some("groups")), SmoothColor::Groups);
    assert_eq!(smooth_color(Some("black")), SmoothColor::Black);
    assert_eq!(smooth_color(Some("material")), SmoothColor::Material);
}

#[test]
fn matrix_to_sun_puts_sun_in_line_zero_and_rest_to_zero() {
    let standing = InWorld::standing([0.0; 3]);
    let m = Car::matrix_to_sun(&standing, PIN_SUN);
    assert_eq!(m[0], PIN_SUN, "with the car facing front, row 0 is the sun");
    assert_eq!(m[1], [0, 0, 0], "row 1 of the base is zero");
    assert_eq!(m[2], [0, 0, 0], "row 2 (no camera) is zero");

    let laid = InWorld {
        orientation: [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        ..InWorld::standing([0.0; 3])
    };
    let md = Car::matrix_to_sun(&laid, PIN_SUN);
    assert_ne!(md[0], m[0], "the orientation rotates the sun into the local frame");
    let a = light_per_normal([0, 4096, 0], &m, &SCENE_LIGHT, WHITE);
    let b = light_per_normal([0, 4096, 0], &md, &SCENE_LIGHT, WHITE);
    assert_eq!(a, [254, 254, 254], "catches the sun from the front");
    assert_eq!(b, [94, 94, 88], "lying down it stays at ambient");
}

#[test]
fn sun_wheel_middle_day_direction_per_middle_day() {
    let (spawn, per_) = (21_600, 79_200);
    let length = |v: [i32; 3]| {
        ((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) as f64).sqrt() / 4096.0
    };
    assert_eq!(sun_direction(50_400, spawn, per_), [0, 3000, 0], "14:00 = noon");
    assert_eq!(sun_direction(21_600, spawn, per_), [-3000, 0, 0], "06:00 = sunrise");
    assert_eq!(sun_direction(79_200, spawn, per_), [3000, 0, 0], "22:00 = sunset");
    for hour in [21_600, 36_000, 50_400, 68_400, 79_200] {
        let v = sun_direction(hour, spawn, per_);
        assert!((length(v) - 0.732).abs() < 0.01, "{hour}: {v:?}");
    }
    let m = Car::matrix_to_sun(&InWorld::standing([0.0; 3]), sun_direction(50_400, spawn, per_));
    assert_eq!(light_per_normal([0, 4096, 0], &m, &SCENE_LIGHT, WHITE), [254, 254, 254]);
    assert_eq!(light_per_normal([0, -4096, 0], &m, &SCENE_LIGHT, WHITE), [94, 94, 88]);
}


#[test]
fn lmcar02_in_flow_has_66_black_of_one_only_index() {
    let Some(cars) = cars() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let c = cars.iter().find(|c| c.name == "LMCAR02").expect("LMCAR02");
    let (from, until) = c.lod_strip(0);
    assert_eq!((from, until), (602, 1057));
    let (smooth, change, black, indices) = summary(c);
    assert_eq!(smooth, 269, "smooth faces in the LOD 0 strip");
    assert_eq!(change, 269, "all change (the light darkens the flat tone)");
    assert_eq!(black, 66, "the 66 residual ones");
    assert_eq!(indices, vec![1127], "a single black index (the LMCAR02 residue)");
    let how_destination = c
        .mesh
        .color_groups
        .iter()
        .flat_map(|g| g.raw_values.iter().copied())
        .any(|b| b & 0x8000 == 0 && b == 1127);
    assert!(!how_destination, "1127 only appears as a calculation");
}

#[test]
fn lmcar01_in_flow_keeps_index_866_77() {
    let Some(cars) = cars() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let c = cars.iter().find(|c| c.name == "LMCAR01").expect("LMCAR01");
    let (smooth, _change, black, indices) = summary(c);
    assert_eq!(smooth, 87);
    assert_eq!(black, 77);
    assert_eq!(indices, vec![866], "the LMCAR01 residue");

    let t = c.color_table(&sun_matrix(), &SCENE_LIGHT);
    let (from, until) = c.lod_strip(0);
    let mut colors: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    for f in &c.mesh.faces[from..until] {
        if MaterialClass::from_code(f.code()) != MaterialClass::Smooth {
            continue;
        }
        let idx = c.mesh.face_vertices[f.first.max(0) as usize].color_index();
        let color = t.get(idx as usize).copied().unwrap_or([0, 0, 0]);
        *colors.entry(color).or_insert(0) += 1;
    }
    assert_eq!(colors.get(&[221, 81, 0]), Some(&3), "orange in the sun: {colors:?}");
    assert_eq!(colors.get(&[82, 30, 0]), Some(&5), "orange in the shade: {colors:?}");
    assert_eq!(colors.get(&[0, 0, 0]), Some(&77), "the black ones of 866: {colors:?}");
}

#[test]
fn the_49_cars_in_flow_give_9253_smooth_and_4740_black() {
    let Some(cars) = cars() else {
        eprintln!("[skip] no game installation");
        return;
    };
    assert_eq!(cars.len(), 49, "the 49 cars of lmcar.trk");
    let (mut smooth, mut change, mut black) = (0usize, 0usize, 0usize);
    for c in &cars {
        let (l, m, p, _) = summary(c);
        smooth += l;
        change += m;
        black += p;
    }
    assert_eq!(smooth, 9_253);
    assert_eq!(change, 5_767);
    assert_eq!(black, 4_740);
}
