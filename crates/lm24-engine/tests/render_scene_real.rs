//! Scene description tests against the installed game files. Skipped without a game installation.
//!
//! They check, on the 14 tracks, that the list follows the phase order of `RaceRender` (sky → grid
//! → objects → transparencies → sun), that every grid face appears exactly once, that all textures
//! resolve, and that a car can be drawn on the track.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lm24_data::race_drawing::PassState;
use lm24_data::tex::TexFile;
use lm24_data::tex_cars::CarTexFile;
use lm24_data::trk::TrkFile;

use lm24_engine::car::{Car, InWorld};
use lm24_engine::render::{
    races_per_material, mount, CarInScene, Phase, Geometry, Mode, Pass,
    IdRule, Scene, WHEELS_PER_CAR,
};
use lm24_engine::world::{World, Textures};

fn root() -> Option<PathBuf> {
    let root = lm24_core::game_dir::root();
    lm24_core::game_dir::exists(&root).then_some(root)
}

struct InstalledTrack {
    number: u32,
    trk: PathBuf,
    tex: PathBuf,
}

fn tracks() -> Option<Vec<InstalledTrack>> {
    let root = root()?;
    let out: Vec<InstalledTrack> = lm24_core::game_dir::tracks(&root)
        .into_iter()
        .map(|t| {
            let tex = t
                .trk
                .parent()
                .unwrap_or(Path::new("."))
                .join(format!("{}.tex", t.dir_name));
            InstalledTrack {
                number: t.number,
                trk: t.trk,
                tex,
            }
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

fn track_scene(p: &InstalledTrack, darkness: u8, passes: &PassState) -> Scene {
    let t = TrkFile::open(&p.trk).unwrap_or_else(|e| panic!("{}: {e}", p.trk.display()));
    let tex = TexFile::open(&p.tex).unwrap_or_else(|e| panic!("{}: {e}", p.tex.display()));
    let world = World::from_trk(&t, lm24_engine::world::Weather::empty());
    let textures = Textures::new(&tex);
    mount(&world, &textures, &[], darkness, passes)
}

#[test]
fn the_14_track_scene_mount_in_order_and_without_gray() {
    let Some(tracks) = tracks() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let passes = PassState::default();
    let mut total_drawables = 0usize;
    let mut total_faces = 0usize;
    let mut total_panels = 0usize;
    let mut total_lit = 0usize;

    for p in &tracks {
        let t = TrkFile::open(&p.trk).expect("should open");
        let tex = TexFile::open(&p.tex).expect("the track .tex should open");
        let world = World::from_trk(&t, lm24_engine::world::Weather::empty());
        let textures = Textures::new(&tex);

        let day = mount(&world, &textures, &[], 0, &passes);
        assert!(
            day.phases_in_order(),
            "{}: the scene is out of order",
            p.trk.display()
        );
        assert_eq!(
            day.from_phase(Phase::Sky).count(),
            lm24_engine::render::SKY_N_BANDS,
            "{}: the sky has 5 bands",
            p.trk.display()
        );
        assert_eq!(
            day.from_phase(Phase::Sun).count(),
            1,
            "{}: the sun is missing",
            p.trk.display()
        );
        assert_eq!(
            day.from_phase(Phase::Grid)
                .filter(|d| d.pass == Pass::Lit)
                .count(),
            0,
            "{}: there can be no lit pass by day",
            p.trk.display()
        );

        let rules = day.by_rule();
        assert!(
            rules.contains_key(&IdRule::Face),
            "{}: no texture came from the face rule",
            p.trk.display()
        );
        assert!(
            rules.contains_key(&IdRule::Panel),
            "{}: no panel resolved by `id − 99`",
            p.trk.display()
        );
        assert!(
            rules.contains_key(&IdRule::Name),
            "{}: the sky did not resolve by name",
            p.trk.display()
        );

        let mut seen: Vec<usize> = Vec::new();
        let mut races = 0usize;
        let mut by_cell: std::collections::BTreeMap<usize, usize> =
            std::collections::BTreeMap::new();
        for d in day
            .drawables
            .iter()
            .filter(|d| {
                matches!(d.pass, Pass::Base | Pass::Accumulated)
                    && matches!(d.geometry, Geometry::Cell { .. })
            })
        {
            races += 1;
            if let Geometry::Cell { cell, faces } = &d.geometry {
                seen.extend(faces.iter().copied());
                *by_cell.entry(*cell).or_insert(0) += faces.len();
            }
        }
        for c in world.track.cells.iter().filter(|c| c.has_mesh()) {
            let n = by_cell.get(&c.index).copied().unwrap_or(0);
            assert_eq!(
                n,
                c.faces.len(),
                "{}: cell {} ({}, {}) should have {} faces and has {n}",
                p.trk.display(),
                c.index,
                c.line,
                c.column,
                c.faces.len()
            );
        }
        let expected_lines: usize = world
            .track
            .cells
            .iter()
            .filter(|c| c.has_mesh())
            .map(|c| c.faces.len())
            .sum();
        assert_eq!(
            seen.len(),
            expected_lines,
            "{}: drawn faces ≠ grid faces (ground triangles {}, runs {races})\n{}",
            p.trk.display(),
            world.track.n_triangles(),
            day.summary()
        );
        let expected_races: usize = world
            .track
            .cells
            .iter()
            .filter(|c| c.has_mesh())
            .map(|c| races_per_material(&c.faces).len())
            .sum();
        assert_eq!(
            races,
            expected_races,
            "{}: runs per material ≠ those in the file",
            p.trk.display()
        );

        let panels_in_scene = day
            .drawables
            .iter()
            .filter(|d| matches!(d.geometry, Geometry::Panel { .. }))
            .count();
        assert_eq!(
            panels_in_scene,
            world.track.panels.len(),
            "{}: drawn panels ≠ track panels",
            p.trk.display()
        );

        let night = mount(&world, &textures, &[], 220, &passes);
        assert!(night.phases_in_order(), "{}: out of order at night", p.trk.display());
        assert_eq!(night.without_response(), 0, "{}: {}", p.trk.display(), night.summary());
        let expected: usize = world
            .track
            .cells
            .iter()
            .filter(|c| c.has_mesh())
            .flat_map(|c| races_per_material(&c.faces))
            .filter(|(m, _)| {
                world
                    .track
                    .materials
                    .get((*m).max(0) as usize)
                    .and_then(|r| r.second_texture_id())
                    .is_some()
            })
            .count();
        let lit = night
            .from_phase(Phase::Grid)
            .filter(|d| d.pass == Pass::Lit)
            .count();
        assert_eq!(
            lit, expected,
            "{}: the second pass does not match the materials",
            p.trk.display()
        );
        assert!(night
            .from_phase(Phase::Grid)
            .filter(|d| d.pass == Pass::Lit)
            .all(|d| d.material.index().is_some() && d.mode == Mode::FixedAlpha(220)));

        total_lit += lit;

        eprintln!(
            "NOTE: track{:02} \"{}\": {} drawables; grid {} runs / {expected_lines} faces; {} panels; {} lit at night; rules {:?}",
            p.number,
            world.track.name,
            day.drawables.len(),
            day.from_phase(Phase::Grid).count(),
            world.track.panels.len(),
            lit,
            {
                let mut v: Vec<(IdRule, usize)> = rules.into_iter().collect();
                v.sort();
                v
            }
        );

        assert!(night.summary().contains("no answer 0"), "{}", night.summary());
        assert!(night.summary().contains("lit"), "{}", night.summary());

        total_drawables += day.drawables.len();
        total_faces += expected_lines;
        total_panels += world.track.panels.len();
    }

    eprintln!(
        "NOTE: {} tracks, {total_drawables} drawables, {total_faces} faces, {total_panels} panels, {total_lit} runs with a second pass (night).",
        tracks.len()
    );
    assert!(total_faces > 0);
    assert!(total_panels > 0);
}

#[test]
fn transparent_panels_gap_to_alpha_bucket() {
    let Some(tracks) = tracks() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let passes = PassState::default();
    let mut panels_in_bucket = 0usize;
    let mut races_in_bucket = 0usize;
    for p in &tracks {
        let scene = track_scene(p, 0, &passes);
        for d in scene.from_phase(Phase::Transparencies) {
            assert_eq!(d.pass, Pass::Accumulated);
            assert!(
                matches!(d.mode, Mode::FixedAlpha(_) | Mode::Mix),
                "{}: what goes to the bucket has alpha",
                p.trk.display()
            );
            assert!(!d.without_response());
            match d.geometry {
                Geometry::Panel { .. } => panels_in_bucket += 1,
                Geometry::Cell { .. } => races_in_bucket += 1,
                ref g => panic!("{}: {g:?} not expected in the bucket", p.trk.display()),
            }
        }
        for d in scene.from_phase(Phase::Objects) {
            assert!(matches!(d.mode, Mode::Opaque | Mode::Crop));
        }
        assert_eq!(scene.without_response(), 0, "{}", p.trk.display());
        assert!(scene.phases_in_order(), "{}", p.trk.display());
    }
    eprintln!(
        "NOTE: alpha bucket: {panels_in_bucket} panels and {races_in_bucket} grid runs (14 tracks)."
    );

    assert!(
        panels_in_bucket > 0,
        "no transparent panel on the 14 tracks: the bucket was not exercised"
    );
}

#[test]
fn one_real_car_enters_in_scene_with_wheels_before_body() {
    let Some(root) = root() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let p = tracks()
        .and_then(|ps| ps.into_iter().find(|x| x.number == 7))
        .expect("track 07 should be installed");
    let t = TrkFile::open(&p.trk).expect("should open");
    let tex = TexFile::open(&p.tex).expect("the .tex should open");
    let world = World::from_trk(&t, lm24_engine::world::Weather::empty());
    let textures = Textures::new(&tex);

    let car_bytes = std::fs::read(lm24_core::game_dir::cars_trk(&root)).expect("lmcars.trk");
    let names = Car::names(&car_bytes);
    assert!(!names.is_empty());
    let car = Car::from_bytes(&car_bytes, &names[0]).expect("the first car should be built");
    assert_eq!(car.wheels.len(), WHEELS_PER_CAR, "4 wheels");
    assert!(
        car.without_gray(),
        "{}: some car face has no answer",
        car.name
    );
    let tex_car =
        CarTexFile::open(lm24_core::game_dir::cars_tex(&root)).expect("lmcars.tex should open");

    let cel = world
        .track
        .cells_with_mesh()
        .next()
        .expect("track 07 has meshes");
    let (min, max) = cel.box_in_world().expect("has a mesh");
    let center = [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ];
    let spot = InWorld::standing(center);
    let pose = car.resolve_pose(&spot, &[], &lm24_engine::car::PoseParameters::from_car(&car));
    assert!(
        pose.mean_value.iter().all(|v| v.is_finite()),
        "the pose is not finite: {:?}",
        pose.mean_value
    );

    let cars = vec![CarInScene {
        car: &car,
        pose: &pose,
        textures: &tex_car,
        index: 0,
    }];
    let days = [0u8, 220u8];
    for darkness in days {
        let scene = mount(&world, &textures, &cars, darkness, &PassState::default());
        assert!(scene.phases_in_order(), "{}", scene.summary());

        let from_car: Vec<&lm24_engine::render::Drawable> = scene
            .drawables
            .iter()
            .filter(|d| d.transform.is_some())
            .collect();
        let wheels = from_car
            .iter()
            .filter(|d| matches!(d.geometry, Geometry::WheelSprite { .. }))
            .count();
        assert_eq!(wheels, WHEELS_PER_CAR, "{}", scene.summary());
        assert!(
            from_car[..WHEELS_PER_CAR]
                .iter()
                .all(|d| matches!(d.geometry, Geometry::WheelSprite { .. })),
            "wheels must come before the body"
        );
        assert!(
            matches!(from_car[WHEELS_PER_CAR].geometry, Geometry::CarBody { .. }),
            "the body comes after the wheels"
        );

        let body: Vec<&lm24_engine::render::Drawable> = from_car
            .iter()
            .copied()
            .filter(|d| matches!(d.geometry, Geometry::CarBody { .. }))
            .collect();
        assert!(!body.is_empty());
        assert!(body.iter().all(|d| d.material.font
            == lm24_engine::render::TextureSource::Car));
        let resolved = body
            .iter()
            .filter(|d| !d.material.response.without_response())
            .count();
        assert!(resolved > 0, "no body face resolved a texture");
        if darkness == 0 {
            let names: BTreeSet<String> = body
                .iter()
                .filter_map(|d| d.material.name.clone())
                .collect();
            eprintln!(
                "NOTE: {}: {} car drawables (4 wheels + {} body); textures: {:?}",
                car.name,
                from_car.len(),
                body.len(),
                names
            );
        }
    }
}

#[test]
fn track_to_middle_day_has_color_per_vertex() {
    let Some(ps) = tracks() else {
        println!("[skip] no game installation");
        return;
    };
    let Some(p) = ps.iter().find(|p| p.number == 2).or(ps.first()) else {
        return;
    };
    let t = TrkFile::open(&p.trk).unwrap();
    let tex = TexFile::open(&p.tex).unwrap();
    let world = World::from_trk(&t, lm24_engine::world::Weather::empty());
    let textures = Textures::new(&tex);
    let scene = mount(&world, &textures, &[], 0, &PassState::default());
    println!("track normals: {}", world.track.normal.len());
    let (mut corners, mut black) = (0usize, 0usize);
    let mut sum = [0u64; 3];
    let (mut min, mut max) = ([255u8; 3], [0u8; 3]);
    let mut distinct = std::collections::HashSet::new();
    for d in scene.drawables.iter().filter(|d| d.phase == Phase::Grid) {
        let Geometry::Cell { cell, faces } = &d.geometry else {
            continue;
        };
        let cel = &world.track.cells[*cell];
        let table = &scene.cell_colors[*cell];
        for &f in faces {
            for i in cel.faces[f].color {
                let c = table.get(i as usize).copied().unwrap_or([0, 0, 0]);
                corners += 1;
                if c == [0, 0, 0] {
                    black += 1;
                }
                for k in 0..3 {
                    sum[k] += c[k] as u64;
                    min[k] = min[k].min(c[k]);
                    max[k] = max[k].max(c[k]);
                }
                distinct.insert(c);
            }
        }
    }
    let mean_value = sum.map(|s| s / corners.max(1) as u64);
    println!(
        "corners {corners}, black {black} ({:.1} %), min {min:?} max {max:?} mean {mean_value:?}, {} distinct colours",
        black as f64 * 100.0 / corners.max(1) as f64,
        distinct.len()
    );
    assert!(corners > 0);
    assert!(black * 100 < corners, "too many black corners: {black}/{corners}");
    assert!(distinct.len() > 50, "no shading: {} colours", distinct.len());
}
