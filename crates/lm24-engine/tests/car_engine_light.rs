//! Car light with the original's `base[0]`, the one used for drawing
//! (`lm24_engine::render::mount`).
//!
//! The normals stored in `BODY` point into the car. With a "physical" sun direction
//! ([`sun_direction`], `y` up), `p₀ = dir·n` is negative on the faces that look at the sun and the
//! roof falls to the ambient floor. The original's `base[0]` has the sign that matches these inward
//! normals, so the top lights up at noon.

use lm24_engine::car::{
    sun_base, sun_direction, light_per_normal, Car, MaterialClass, LightQ12, MatrixQ12,
    InWorld, SCENE_LIGHT,
};

const WHITE: [u8; 3] = [255, 255, 255];
const SPAWN: i32 = 21_600;
const SUNSET: i32 = 79_200;

// ---------------------------------------------------------------------------
// 1. The engine's `base[0]`
// ---------------------------------------------------------------------------

#[test]
fn sun_base_and_symmetric_in_direction_fisica_y() {
    assert_eq!(sun_direction(50_400, SPAWN, SUNSET), [0, 3000, 0], "noon");
    assert_eq!(sun_base([0, 3000, 0]), [0, -3000, 0], "the original's base at noon");
    assert_eq!(sun_base([876, 2869, 0]), [876, -2869, 0]);
    assert_eq!(sun_base([-2121, 2121, 0]), [-2121, -2121, 0]);
    for hour in [21_600, 36_000, 50_400, 68_400, 79_200] {
        let d = sun_direction(hour, SPAWN, SUNSET);
        assert_eq!(sun_base(sun_base(d)), d);
        assert_eq!(sun_base(d)[0], d[0], "{hour}: x does not change");
        assert_eq!(sun_base(d)[2], d[2], "{hour}: z does not change");
    }
}

#[test]
fn file_ceiling_lights_with_engine_base() {
    let standing = InWorld::standing([0.0; 3]);
    let physics: MatrixQ12 = Car::matrix_to_sun(&standing, sun_direction(50_400, SPAWN, SUNSET));
    let engine: MatrixQ12 = Car::matrix_to_sun(&standing, sun_base(sun_direction(50_400, SPAWN, SUNSET)));

    assert_eq!(
        light_per_normal([0, -4096, 0], &engine, &SCENE_LIGHT, WHITE),
        [254, 254, 254],
        "the file's roof, with the original's base"
    );
    assert_eq!(
        light_per_normal([0, 4096, 0], &engine, &SCENE_LIGHT, WHITE),
        [94, 94, 88],
        "the floor, with the original's base"
    );
    assert_eq!(light_per_normal([0, 4096, 0], &physics, &SCENE_LIGHT, WHITE), [254, 254, 254]);
    assert_eq!(light_per_normal([0, -4096, 0], &physics, &SCENE_LIGHT, WHITE), [94, 94, 88]);
}

#[test]
fn lap_only_in_y_keeps_sun_side() {
    let standing = InWorld::standing([0.0; 3]);
    let d = sun_direction(36_000, SPAWN, SUNSET);
    assert_eq!(d, [-2121, 2121, 0]);
    let engine: MatrixQ12 = Car::matrix_to_sun(&standing, sun_base(d));
    let to_la = light_per_normal([-4096, 0, 0], &engine, &SCENE_LIGHT, WHITE);
    let to_ca = light_per_normal([4096, 0, 0], &engine, &SCENE_LIGHT, WHITE);
    assert_eq!(to_la, [254, 254, 254], "the face towards the sun lights up");
    assert_eq!(to_ca, [94, 94, 88], "the shaded face stays at ambient");
}

// ---------------------------------------------------------------------------
// 2. O `lmcars.trk` real
// ---------------------------------------------------------------------------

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
            .map(|name| Car::from_bytes(&b, name).unwrap_or_else(|e| panic!("{name}: {e}")))
            .collect(),
    )
}

fn skip() -> bool {
    if root().is_none() {
        eprintln!("[skip] no game installation");
        return true;
    }
    false
}

fn strip(g: u32) -> usize {
    match g {
        0..=100 => 0,
        101..=199 => 1,
        _ => 2,
    }
}

fn corners(c: &Car, m: &MatrixQ12) -> [usize; 3] {
    let t = c.color_table(m, &SCENE_LIGHT);
    let mut out = [0usize; 3];
    for f in &c.geometry() {
        for i in f.triangle.color_indices {
            let color = t.get(i as usize).copied().unwrap_or([0, 0, 0]);
            out[strip((color[0] as u32 + color[1] as u32 + color[2] as u32) / 3)] += 1;
        }
    }
    out
}

#[test]
fn file_normal_turned_guard_to_inside() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars.iter().find(|c| c.name == "LMCAR01").expect("LMCAR01");
    let (mut n_neg, mut y_neg, mut n_pos, mut y_pos) = (0usize, 0.0f64, 0usize, 0.0f64);
    for f in &c.geometry() {
        let ny = f.triangle.normal[1];
        if ny.abs() < 0.9 {
            continue;
        }
        let p = f.triangle.positions;
        let ym = (p[0][1] + p[1][1] + p[2][1]) as f64 / 3.0;
        if ny < 0.0 {
            n_neg += 1;
            y_neg += ym;
        } else {
            n_pos += 1;
            y_pos += ym;
        }
    }
    let (my_neg, my_pos) = (y_neg / n_neg as f64, y_pos / n_pos as f64);
    eprintln!(
        "LMCAR01 nearly horizontal normals: {n_neg} with n_y<0 (mean y {my_neg:+.4}) vs {n_pos} with n_y>0 (mean y {my_pos:+.4})"
    );
    assert_eq!((n_neg, n_pos), (136, 34), "the nearly horizontal faces of LOD 0");
    assert!(
        my_neg > my_pos,
        "the faces at the TOP of the mesh have n_y<0: the stored normal points inwards"
    );
}

#[test]
fn lmcar01_lights_with_engine_base() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars.iter().find(|c| c.name == "LMCAR01").expect("LMCAR01");
    let standing = InWorld::standing([0.0; 3]);
    let d = sun_direction(50_400, SPAWN, SUNSET);
    let physics = Car::matrix_to_sun(&standing, d);
    let engine = Car::matrix_to_sun(&standing, sun_base(d));
    let with_physics = corners(c, &physics);
    let with_engine = corners(c, &engine);
    eprintln!("LMCAR01 (LOD 0): physics {with_physics:?} | engine base {with_engine:?}");
    let sentences = "(floor<=100 | middle | lit>=200)";
    assert_eq!(with_physics, [1283, 94, 75], "{sentences} with the physical direction");
    assert_eq!(with_engine, [607, 140, 705], "{sentences} with the engine base");
    assert!(
        with_engine[2] > with_physics[2] * 5,
        "the original's base lights about 10x more corners than the physical direction"
    );
}

#[test]
fn lmcar02_lights_with_engine_base() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars.iter().find(|c| c.name == "LMCAR02").expect("LMCAR02");
    let standing = InWorld::standing([0.0; 3]);
    let d = sun_direction(50_400, SPAWN, SUNSET);
    let with_physics = corners(c, &Car::matrix_to_sun(&standing, d));
    let with_engine = corners(c, &Car::matrix_to_sun(&standing, sun_base(d)));
    eprintln!("LMCAR02 (LOD 0): physics {with_physics:?} | engine base {with_engine:?}");
    assert_eq!(with_physics, [1290, 53, 22]);
    assert_eq!(with_engine, [966, 59, 340]);
}

#[test]
fn the_49_cars_light_with_engine_base() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    assert_eq!(cars.len(), 49);
    let standing = InWorld::standing([0.0; 3]);
    let d = sun_direction(50_400, SPAWN, SUNSET);
    let physics = Car::matrix_to_sun(&standing, d);
    let engine = Car::matrix_to_sun(&standing, sun_base(d));
    let (mut a, mut b) = ([0usize; 3], [0usize; 3]);
    for c in &cars {
        let fa = corners(c, &physics);
        let fm = corners(c, &engine);
        for k in 0..3 {
            a[k] += fa[k];
            b[k] += fm[k];
        }
    }
    eprintln!("49 cars (LOD 0): physical {a:?} | original's base {b:?}");
    assert_eq!(a, [61_440, 3_955, 2_291]);
    assert_eq!(b, [32_639, 8_450, 26_597]);
    assert_eq!(a.iter().sum::<usize>(), b.iter().sum::<usize>());
}

#[test]
fn scene_light_and_from_track_co1_to_middle_day() {
    let expected: LightQ12 = [[16320, 0, 16320], [16320, 0, 16320], [16320, 0, 12800]];
    assert_eq!(SCENE_LIGHT, expected);
    let from_count = lm24_engine::car::light_of_one_track([255, 255, 255], [255, 255, 200], 1.0);
    assert_eq!(from_count, SCENE_LIGHT);
}

#[test]
fn drawing_uses_engine_base_and_not_direction_fisica() {
    let d = sun_direction(50_400, SPAWN, SUNSET);
    assert_eq!(lm24_engine::car::drawing_sun(d), [0, -3000, 0], "`base` is the default");
    assert_eq!(
        lm24_engine::car::drawing_sun(d),
        sun_base(d),
        "the drawing and the sun base are the same thing"
    );
    if std::env::var("LM24_CAR_SUN").is_err() {
        std::env::set_var("LM24_CAR_SUN", "physical");
        assert_eq!(lm24_engine::car::drawing_sun(d), d, "the physical comparison");
        std::env::remove_var("LM24_CAR_SUN");
    }
    assert_eq!(lm24_engine::car::drawing_sun(d), sun_base(d), "and back to the base");
}

#[test]
fn counted_faces_are_drawn() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let c = cars.iter().find(|c| c.name == "LMCAR01").expect("LMCAR01");
    let (mut tex, mut smooth) = (0usize, 0usize);
    for f in &c.geometry() {
        match f.class {
            MaterialClass::Textured => tex += 1,
            MaterialClass::Smooth => smooth += 1,
            MaterialClass::Transparent => {}
        }
    }
    assert_eq!((tex, smooth), (397, 87), "LMCAR01 in the LOD 0 strip");
}
