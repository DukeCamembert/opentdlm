//! The car's shine (`FUN_0045e4e0`). Tests with `lmcars.trk` are skipped without a game
//! installation.

use lm24_engine::car::{
    environment_base, environment_reflection, Car, InWorld, ReflectionView,
    DEFAULT_REFLECTION_SLOTS,
};

/// The camera at the origin looking along `+z`: block `0x6fd428` is (right, up, −front).
fn view_to_more_z(camera: [f32; 3]) -> ReflectionView {
    ReflectionView::new(
        camera,
        [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
        DEFAULT_REFLECTION_SLOTS,
    )
}

/// Slots 180/0 of the 34 `.coN` give the environment `Rx(180°) = diag(1, −1, −1)`.
#[test]
fn co_environment_is_rx_180() {
    assert_eq!(
        environment_base(180, 0),
        [[4096, 0, 0], [0, -4096, 0], [0, 0, -4096]]
    );
    assert_eq!(
        environment_base(0, 0),
        [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]]
    );
}

#[test]
fn reflection_of_front_done_counts_hand() {
    let v = view_to_more_z([0.0; 3]);
    let m = v.matrix();
    assert_eq!(m, [[-4096, 0, 0], [0, -4096, 0], [0, 0, 4096]]);
    let c = environment_reflection([0.0, 0.0, 1.0], [0.0, 0.0, -1.0], &v, &m);
    assert_eq!(c, Some([128, 0, 64]));
    assert_eq!(
        environment_reflection([0.0, 0.0, -1.0], [0.0, 0.0, -1.0], &v, &m),
        None
    );
}

fn lmcar02() -> Option<Car> {
    let root = lm24_core::game_dir::root();
    if !lm24_core::game_dir::exists(&root) {
        eprintln!("[skip] no game installation");
        return None;
    }
    let b = std::fs::read(lm24_core::game_dir::cars_trk(&root)).ok()?;
    Car::from_bytes(&b, "LMCAR02").ok()
}

#[test]
fn in_lmcar02_glow_covers_faces_and_lights_that_this_turned_to_top() {
    let Some(c) = lmcar02() else { return };
    for z in [-0.23f32, 0.23] {
        let cam = [0.0, 0.05, z];
        let f = {
            let l = (0.05f32 * 0.05 + z * z).sqrt();
            [0.0, -0.05 / l, -z / l]
        };
        let r2 = [-f[0], -f[1], -f[2]];
        let n0 = (r2[2] * r2[2] + r2[0] * r2[0]).sqrt();
        let r0 = [r2[2] / n0, 0.0, -r2[0] / n0];
        let r1 = [
            r2[1] * r0[2] - r2[2] * r0[1],
            r2[2] * r0[0] - r2[0] * r0[2],
            r2[0] * r0[1] - r2[1] * r0[0],
        ];
        assert!(r1[1] > 0.9, "the top row is +y: {r1:?}");
        let view = ReflectionView::new(cam, [r0, r1, r2], DEFAULT_REFLECTION_SLOTS);
        let e = c.reflection_inputs(&InWorld::standing([0.0; 3]), &view);
        assert_eq!(e.len(), 556, "the writes of the c4c list");
        let destinations: std::collections::HashSet<u16> = e.iter().map(|(d, _)| *d).collect();
        let mut corners = 0;
        for face in c
            .geometry()
            .iter()
            .filter(|f| (1u32 << (f.code & 0x1f)) & 0x608 != 0)
        {
            for i in face.triangle.color_indices {
                assert!(destinations.contains(&(i + 1)), "corner {i} without entry i+1");
                corners += 1;
            }
        }
        assert_eq!(corners, 1113);
        let mut destination_normal = std::collections::HashMap::new();
        let mut current = None;
        for p in c.reflection_steps() {
            match p {
                lm24_engine::car::ReflectionStep::Compute { normal, .. } => {
                    current = c.normal(normal)
                }
                lm24_engine::car::ReflectionStep::Write { destination } => {
                    if let Some(n) = current {
                        destination_normal.insert(destination, n);
                    }
                }
            }
        }
        let (mut top, mut nc, mut side, mut nl) = (0f64, 0, 0f64, 0);
        for (d, rgb) in &e {
            let n = destination_normal[d];
            if n[1].abs() > 3000 {
                top += rgb[1] as f64;
                nc += 1;
            } else {
                side += rgb[1] as f64;
                nl += 1;
            }
        }
        let (top, side) = (top / nc as f64, side / nl as f64);
        eprintln!("camera z {z}: mean intensity from above {top:.0}, from the side {side:.0}");
        assert!(top > 2.0 * side, "above {top:.0} vs side {side:.0}");
    }
}

/// The 4 LOD strips of `LMCAR02` (`Car::all_strips`, Car Detail Low/Medium/High): the geometry
/// holds the 1057 faces and each tells its strip (57/183/362/455 of `pre`; LOD 0 is
/// `[602, 1057)`). Without them (Max), only the 455 of strip 0.
#[test]
fn the_4_lod_strips_of_lmcar02() {
    if std::env::var("LM24_CAR_LOD").is_ok() {
        eprintln!("[skip] LM24_CAR_LOD set");
        return;
    }
    let Some(mut c) = lmcar02() else { return };
    let only_0 = c.geometry();
    assert_eq!(only_0.len(), 455);
    assert!((0..only_0.len()).all(|k| c.face_strip(k) == 0));
    c.all_strips = true;
    let all = c.geometry();
    assert_eq!(all.len(), 1057);
    let mut per_strip = [0usize; 4];
    for k in 0..all.len() {
        per_strip[c.face_strip(k) as usize] += 1;
    }
    assert_eq!(per_strip, [455, 362, 183, 57]);
    // Strip 0 of the 4 is the same geometry as strip 0 alone.
    assert_eq!(all[602].triangle.positions, only_0[0].triangle.positions);
}
