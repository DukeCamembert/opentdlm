//! Colour lit by the normal (bit 15 of `c52`) and the reflection (`c4c`), with a hand-made case and
//! with the real `lmcars.trk` (`light_per_normal`, `Car::color_table`, `Car::reflection_steps`).
//! Skipped without a game installation.
//!
//! The formula tests use the [`SCENE_LIGHT`] constant so they do not depend on `LM24_CAR_LIGHT`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm24_data::lmcars_body::{BodyFace, BodyFaceVertex, BodyMesh, ColorGroup};
use lm24_engine::car::{
    light_per_normal, Car, MaterialClass, MatrixQ12, InWorld, ReflectionStep, SCENE_LIGHT,
};


const IDENTITY: MatrixQ12 = [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]];

#[allow(dead_code)]
const ROTATED_90: MatrixQ12 = [[0, 4096, 0], [-4096, 0, 0], [0, 0, 4096]];

fn mesh() -> BodyMesh {
    BodyMesh {
        start: 0,
        end: 0,
        pre: [0; 8],
        vertices: vec![[0, 0, 0], [4096, 0, 0], [0, 4096, 0]],
        bounds: [0; 6],
        faces: vec![BodyFace {
            first: 0,
            plane: [0, 4096, 0, 0],
            extra: [0, 0],
        }],
        objects: Vec::new(),
        list8: Vec::new(),
        face_vertices: (0..3)
            .map(|i| BodyFaceVertex {
                raw: (10u32 << 16) | (i as u32),
                uv: [0.5, 0.5, 0.0, 0.0],
            })
            .collect(),
        colors: vec![[0, 0, 0]; 256],
        color_groups: Vec::new(),
        c4c: Vec::new(),
        tail_u32: [0; 2],
        rest_counts: [0; 5],
        tail_shorts: [0; 15],
    }
}

fn car(groups: Vec<ColorGroup>, normal: Vec<[i16; 3]>, c4c: Vec<u16>) -> Car {
    let mut m = mesh();
    m.color_groups = groups;
    m.c4c = c4c;
    Car {
        name: "LMTEST".into(),
        transformed: Default::default(),
        header: [0; 3],
        mesh: m,
        materials: Vec::new(),
        normal,
        wheels: Vec::new(),
        all_strips: false,
        forced_lod: None,
    }
}

fn group(color: [u8; 3], raw_values: Vec<u16>) -> ColorGroup {
    ColorGroup {
        color,
        indices: raw_values.iter().map(|b| b & 0x7FFF).collect(),
        lit: raw_values
            .iter()
            .filter(|b| *b & 0x8000 != 0)
            .map(|b| b & 0x7FFF)
            .collect(),
        raw_values,
    }
}


const WHITE: [u8; 3] = [255, 255, 255];

const PIN_SUN: MatrixQ12 = [[0, 3000, 0], [0, 0, 0], [0, 0, 0]];

const NIGHT_LIGHT: MatrixQ12 = [[4032, 0, 0], [4032, 0, 0], [4032, 0, 0]];

#[test]
fn computed_numbers_hand_bit_15_formula() {
    let top = light_per_normal([0, 4096, 0], &PIN_SUN, &SCENE_LIGHT, WHITE);
    assert_eq!(top, [254, 254, 254], "normal facing the sun");
    for n in [[4096, 0, 0], [-4096, 0, 0], [0, -4096, 0]] {
        let color = light_per_normal(n, &PIN_SUN, &SCENE_LIGHT, WHITE);
        assert_eq!(color, [94, 94, 88], "normal {n:?} (ambient only)");
    }
}

#[test]
fn night_light_shows_sun_gradient() {
    let case = |n: [i16; 3]| light_per_normal(n, &PIN_SUN, &NIGHT_LIGHT, WHITE);
    assert_eq!(case([0, 4096, 0]), [155, 155, 155]);
    assert_eq!(case([4096, 0, 0]), [63, 63, 63]);
    assert_eq!(case([3547, 2048, 0]), [109, 109, 109]);
}

#[test]
fn group_color_and_albedo_and_multiplies_light() {
    let white = light_per_normal([4096, 0, 0], &PIN_SUN, &SCENE_LIGHT, WHITE);
    let purple = light_per_normal([4096, 0, 0], &PIN_SUN, &SCENE_LIGHT, [56, 0, 38]);
    assert_eq!(white, [94, 94, 88]);
    assert_eq!(purple, [((56u32 * 95) >> 8) as u8, 0, ((38u32 * 89) >> 8) as u8]);
    assert_eq!(purple, [20, 0, 13]);
}

#[test]
fn object_wheel_normal_matrix() {
    let front = InWorld::standing([0.0; 3]);
    let laid = InWorld {
        orientation: [
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        ..InWorld::standing([0.0; 3])
    };
    let m_front = Car::matrix_to_sun(&front, SUN);
    let m_laid = Car::matrix_to_sun(&laid, SUN);
    let a = light_per_normal([0, 4096, 0], &m_front, &SCENE_LIGHT, WHITE);
    let b = light_per_normal([0, 4096, 0], &m_laid, &SCENE_LIGHT, WHITE);
    assert_eq!(a, [254, 254, 254], "facing front: the top catches the sun");
    assert_eq!(b, [94, 94, 88], "lying down: the top no longer catches the sun");
    assert_ne!(a, b, "the matrix changes the result");
}

const SUN: [i32; 3] = [0, 3000, 0];

fn sun_pin_matrix() -> MatrixQ12 {
    Car::matrix_to_sun(&InWorld::standing([0.0; 3]), SUN)
}


#[test]
fn flow_c52_writes_in_previous_computation_destinations_color() {
    let c = car(
        vec![
            group([10, 20, 30], vec![50, 60]),
            group([255, 255, 255], vec![0x8000 | 1, 70, 80]),
        ],
        vec![[4096, 0, 0], [0, 4096, 0]],
        Vec::new(),
    );
    let t = c.color_table(&IDENTITY, &SCENE_LIGHT);
    assert_eq!(t[50], [10, 20, 30], "destination before the first calculation");
    assert_eq!(t[60], [10, 20, 30]);
    assert_eq!(t[70], [94, 94, 88], "destination after the calculation");
    assert_eq!(t[80], [94, 94, 88], "the same calculation in 2 destinations");
    assert_eq!(t[1], [0, 0, 0], "index 1 is only a calculation: it stays black");
}

#[test]
fn one_group_that_begins_with_one_computation_never_writes_flat_color() {
    let c = car(
        vec![group([255, 0, 0], vec![0x8000, 70])],
        vec![[0, 4096, 0]],
        Vec::new(),
    );
    let t = c.color_table(&IDENTITY, &SCENE_LIGHT);
    assert_eq!(t[70], [94, 0, 0], "the flat red never reaches the table");
    assert_ne!(t[70], [255, 0, 0]);
}

#[test]
fn last_group_that_writes_wins() {
    let c = car(
        vec![
            group([255, 255, 255], vec![70]),
            group([56, 0, 38], vec![70]),
        ],
        Vec::new(),
        Vec::new(),
    );
    let t = c.color_table(&IDENTITY, &SCENE_LIGHT);
    assert_eq!(t[70], [56, 0, 38], "the second group writes over the first");
    assert_eq!(c.index_color(70), [255, 255, 255]);
}

#[test]
fn steps_c4c_are_one_computation_flow_and_destinations() {
    let c = car(
        Vec::new(),
        Vec::new(),
        vec![0x8000 | 2, 5, 70, 71, 0x8000, 9],
    );
    assert_eq!(
        c.reflection_steps(),
        vec![
            ReflectionStep::Compute {
                normal: 2,
                vertex: 5
            },
            ReflectionStep::Write { destination: 70 },
            ReflectionStep::Write { destination: 71 },
            ReflectionStep::Compute {
                normal: 0,
                vertex: 9
            },
        ]
    );
}

// ---------------------------------------------------------------------------
// 3. O `lmcars.trk` real
// ---------------------------------------------------------------------------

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

fn color_index(c: &Car, f: &BodyFace) -> u16 {
    c.mesh.face_vertices[f.first.max(0) as usize].color_index()
}

fn class(f: &BodyFace) -> MaterialClass {
    MaterialClass::from_code(f.code())
}

#[test]
fn the_49_cars_has_45_per_index_hundred_with_bit_15_and_pool_arrives() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    assert_eq!(cars.len(), 49);
    let (mut indices, mut bit15, mut outside) = (0usize, 0usize, 0usize);
    for c in &cars {
        indices += c.mesh.color_groups.iter().map(|g| g.indices.len()).sum::<usize>();
        bit15 += c.mesh.color_groups.iter().map(|g| g.lit.len()).sum::<usize>();
        let max = c
            .mesh
            .color_groups
            .iter()
            .flat_map(|g| g.lit.iter().copied())
            .max()
            .unwrap_or(0);
        if max as usize >= c.normal.len() {
            outside += 1;
            eprintln!("{}: normal {max} >= pool {}", c.name, c.normal.len());
        }
    }
    eprintln!("49 cars: {indices} indices, {bit15} with bit 15; outside the pool: {outside}");
    assert_eq!(indices, 67_099, "indices of the c52 lists of the 49 cars");
    assert_eq!(bit15, 30_178, "those with bit 15 (45.0%)");
    assert_eq!(outside, 0, "an index with bit 15 always fits in the normal pool");
}

#[test]
fn lmcar01_with_flow_table() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars.iter().find(|c| c.name == "LMCAR01").expect("LMCAR01");
    let (from, until) = c.lod_strip(0);
    assert_eq!((from, until), (596, 1080));

    let t = c.color_table(&sun_pin_matrix(), &SCENE_LIGHT);
    let mut smooth = 0;
    let mut black = 0;
    let mut colors: Vec<[u8; 3]> = Vec::new();
    for f in &c.mesh.faces[from..until] {
        if class(f) != MaterialClass::Smooth {
            continue;
        }
        smooth += 1;
        let color = t[color_index(c, f) as usize];
        if color == [0, 0, 0] {
            black += 1;
        } else {
            colors.push(color);
        }
    }
    colors.sort();
    eprintln!("LMCAR01: {smooth} smooth, {black} black, colours {colors:?}");
    assert_eq!(smooth, 87, "smooth faces in the LOD 0 strip");
    assert_eq!(black, 77, "the 77 residual ones (index 866)");
    assert_eq!(
        colors,
        vec![
            [63, 64, 62],
            [63, 64, 62],
            [82, 30, 0],
            [82, 30, 0],
            [82, 30, 0],
            [82, 30, 0],
            [82, 30, 0],
            [221, 81, 0],
            [221, 81, 0],
            [221, 81, 0],
        ],
        "the 10 smooth ones with a colour (flow table, real noon light)"
    );
}

#[test]
fn lmcar02_with_flow_table_has_66_smooth_without_color() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars.iter().find(|c| c.name == "LMCAR02").expect("LMCAR02");
    let (from, until) = c.lod_strip(0);
    assert_eq!((from, until), (602, 1057));
    let t = c.color_table(&sun_pin_matrix(), &SCENE_LIGHT);
    let (mut smooth, mut old_black, mut new_black, mut purple) =
        (0usize, 0usize, 0usize, 0usize);
    for f in &c.mesh.faces[from..until] {
        if class(f) != MaterialClass::Smooth {
            continue;
        }
        smooth += 1;
        let idx = color_index(c, f);
        if c.index_color(idx) == [0, 0, 0] {
            old_black += 1;
        }
        let color = t[idx as usize];
        if color == [0, 0, 0] {
            new_black += 1;
        } else if color[1] == 0 && color[2] > 0 {
            purple += 1;
        }
    }
    eprintln!(
        "LMCAR02: {smooth} smooth; black before {old_black}, now {new_black}; purple (darker) {purple}"
    );
    assert_eq!(smooth, 269);
    assert_eq!(old_black, 0, "the old rule left no black smooth faces");
    assert_eq!(new_black, 66, "the flow table leaves 66 without colour");
    assert_eq!(purple, 203, "269 − 66 black ones, all purple");
}

#[test]
fn textured_faces_carry_color_per_corner() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars.iter().find(|c| c.name == "LMCAR02").expect("LMCAR02");
    let (from, until) = c.lod_strip(0);
    let t = c.color_table(&sun_pin_matrix(), &SCENE_LIGHT);
    let triangles = c.triangles();
    let (mut faces, mut corners, mut black) = (0usize, 0usize, 0usize);
    let (mut different_indices, mut different_colors) = (0usize, 0usize);
    for (f, tri) in c.mesh.faces[from..until].iter().zip(&triangles[from..until]) {
        if class(f) != MaterialClass::Textured {
            continue;
        }
        faces += 1;
        let fv = &c.mesh.face_vertices[f.first as usize..f.first as usize + 3];
        let mut colors = [[0u8; 3]; 3];
        for k in 0..3 {
            assert_eq!(tri.color_indices[k], fv[k].color_index());
            colors[k] = t[tri.color_indices[k] as usize];
            corners += 1;
            if colors[k] == [0, 0, 0] {
                black += 1;
            }
        }
        if tri.color_indices[0] != tri.color_indices[1] || tri.color_indices[0] != tri.color_indices[2]
        {
            different_indices += 1;
        }
        if colors[0] != colors[1] || colors[0] != colors[2] {
            different_colors += 1;
        }
    }
    eprintln!(
        "LMCAR02 (LOD 0): {faces} textured / {corners} corners; {black} black; {different_indices} faces with 3 different indices; {different_colors} with 3 different colours"
    );
    assert_eq!(faces, 186, "the textured faces of the LOD 0 strip");
    assert_eq!(black, 0, "in sunlight no textured corner is black");
    assert_eq!(different_indices, 182);
    assert!(
        different_colors > 0,
        "some faces must have 3 corners of different colours (Gouraud)"
    );
}

#[test]
fn c4c_never_writes_in_a_face_color_index() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let (mut steps, mut calc, mut dest) = (0usize, 0usize, 0usize);
    let (mut inter_total, mut with_inter, mut with_866) = (0usize, 0usize, 0usize);
    for c in &cars {
        let ps = c.reflection_steps();
        steps += ps.len();
        calc += ps
            .iter()
            .filter(|p| matches!(p, ReflectionStep::Compute { .. }))
            .count();
        let ds: BTreeSet<u16> = ps
            .iter()
            .filter_map(|p| match p {
                ReflectionStep::Write { destination } => Some(*destination),
                _ => None,
            })
            .collect();
        dest += ds.len();
        let fs: BTreeSet<u16> = c
            .mesh
            .faces
            .iter()
            .filter(|f| f.first >= 0)
            .map(|f| color_index(c, f))
            .collect();
        let inter = ds.intersection(&fs).count();
        inter_total += inter;
        if inter > 0 {
            with_inter += 1;
        }
        if ds.contains(&866) {
            with_866 += 1;
        }
    }
    eprintln!(
        "c4c: {steps} steps ({calc} calculations + {dest} destinations); destinations that are face indices: {inter_total} ({with_inter}/49 cars); 866 is a destination in {with_866}/49"
    );
    assert_eq!(steps, 50_781);
    assert_eq!(calc, 23_088);
    assert_eq!(dest, 27_693);
    assert_eq!(inter_total, 0, "FUN_0045e4e0 never writes to a face index");
    assert_eq!(with_inter, 0);
    assert_eq!(with_866, 27);
}

#[test]
fn lmcar01_has_1537_values_in_c4c_and_866_is_not_destination() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars.iter().find(|c| c.name == "LMCAR01").expect("LMCAR01");
    assert_eq!(c.mesh.c4c.len(), 1537);
    let ps = c.reflection_steps();
    assert_eq!(ps.len(), 1050);
    assert_eq!(
        ps[0],
        ReflectionStep::Compute {
            normal: 317,
            vertex: 127
        }
    );
    let ds: BTreeSet<u16> = ps
        .iter()
        .filter_map(|p| match p {
            ReflectionStep::Write { destination } => Some(*destination),
            _ => None,
        })
        .collect();
    assert!(!ds.contains(&866), "the mirror plate of LMCAR01 is not a destination");
    assert_eq!(ds.len(), 563);
}
