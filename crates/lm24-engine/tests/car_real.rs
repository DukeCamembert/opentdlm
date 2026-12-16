//! Car tests against the installed game files, read at run time. Without a game installation they
//! are skipped.
//!
//! They check that the 49 cars of `lmcars.trk` can be built, that the 4 wheels fall inside the mesh
//! box, that every face resolves its texture through the material table, and that a car rests on
//! the track with sane contacts.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm24_data::tex_cars::CarTexFile;
use lm24_data::trk::TrkFile;

use lm24_engine::car::{Car, Axis, InWorld, PoseParameters, TextureResolution};
use lm24_engine::ground::GroundTriangle;
use lm24_engine::world::Track;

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
    let path = lm24_core::game_dir::cars_trk(&root);
    let b = std::fs::read(&path).ok()?;
    Some(
        Car::names(&b)
            .iter()
            .map(|name| Car::from_bytes(&b, name).unwrap_or_else(|e| panic!("{name}: {e}")))
            .collect(),
    )
}

#[test]
fn the_49_cars_mount_if_and_mesh_closes() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    assert_eq!(cars.len(), 49, "cars (LMCARnn sections)");

    let mut total_faces = 0usize;
    let mut total_vertices = 0usize;
    let mut identity = 0usize;
    for c in &cars {
        let nv = c.mesh.vertices.len();
        let nf = c.mesh.faces.len();
        assert!((250..=322).contains(&nv), "{}: {nv} vertices", c.name);
        assert!((925..=1183).contains(&nf), "{}: {nf} faces", c.name);
        assert!(c.transformed.is_identity(), "{}: transform", c.name);
        identity += 1;
        total_faces += nf;
        total_vertices += nv;
        let tri = c.triangles().len();
        assert!(tri > 0 && tri <= nf, "{}: {tri} triangles", c.name);
    }
    assert_eq!(identity, 49, "identity transform");
    eprintln!("total: {total_vertices} vertices, {total_faces} faces");
    assert_eq!(total_faces, 51_350, "total faces");
    let mut headers = BTreeSet::new();
    for c in &cars {
        headers.insert(c.header);
    }
    eprintln!("the 3 header i16 (payload + 0x30), distinct: {headers:?}");
}

#[test]
fn the_4_wheels_fall_inside_box_and_sprite_and_are() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let mut total = 0usize;
    let mut inside = 0usize;
    let mut uv_ok = 0usize;
    let mut side_ok = 0usize;
    let mut side_per_name_ok = 0usize;
    let mut distinct_side = BTreeSet::new();
    for c in &cars {
        assert_eq!(c.wheels.len(), 4, "{}: wheels", c.name);
        let (mn, mx) = c.box_();
        assert_eq!(c.wheels[0].axis, Axis::Front, "{}", c.name);
        assert_eq!(c.wheels[1].axis, Axis::Front, "{}", c.name);
        assert_eq!(c.wheels[2].axis, Axis::Behind, "{}", c.name);
        assert_eq!(c.wheels[3].axis, Axis::Behind, "{}", c.name);
        for r in &c.wheels {
            total += 1;
            let p = r.position_in_world();
            if (mn[0]..=mx[0]).contains(&p[0]) && (mn[2]..=mx[2]).contains(&p[2]) {
                inside += 1;
            }
            if r.sprite.uv.iter().all(|v| (0.0..=1.0).contains(v)) {
                uv_ok += 1;
            }
            distinct_side.insert(r.sprite.side_middle);
            let sign = r.side.sign();
            let ok_side = (p[0] > 0.0) == (sign > 0);
            let ok_axis = (p[2] > 0.0) == (r.axis == Axis::Front);
            if ok_side && ok_axis {
                side_ok += 1;
            }
            if r.name.ends_with("LWHEEL") == (p[0] > 0.0) {
                side_per_name_ok += 1;
            }
        }
    }
    assert_eq!(total, 196, "196 wheels in the 49 cars");
    assert_eq!(inside, 196, "position inside the box (X,Z)");
    assert_eq!(uv_ok, 196, "4 UVs in [0,1]");
    assert_eq!(side_ok, 196, "side/axle by sign");
    eprintln!("the side in the NAME agrees: {side_per_name_ok}/196");
    assert!(distinct_side.iter().all(|v| (49..=60).contains(v)));
    eprintln!("distinct half sides: {:?}", distinct_side);
}

#[test]
fn all_faces_resolve_and_id_0_and_paint() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let mut faces = 0usize;
    let mut in_list = 0usize;
    let mut paint = 0usize;
    let mut paint_to_top = 0usize;
    let mut histogram: std::collections::BTreeMap<i32, usize> = std::collections::BTreeMap::new();
    for c in &cars {
        assert!(c.without_gray(), "{}: some faces have no answer", c.name);
        let mat0 = c.material(0).expect("material 0");
        assert!(mat0.valid_texture(), "{}: texture of material 0", c.name);
        let n = c.materials.len() as i32;
        let mut used = BTreeSet::new();
        for f in &c.mesh.faces {
            used.insert(f.index());
        }
        let outside: Vec<i32> = used.iter().copied().filter(|i| *i >= n).collect();
        assert!(outside.is_empty(), "{}: indices outside the list of {n}: {outside:?}", c.name);
        assert!(
            (0..n).any(|i| used.contains(&i)),
            "{}: no face uses the listed materials",
            c.name
        );
        for f in &c.geometry() {
            faces += 1;
            match f.texture {
                TextureResolution::Index { material, .. } => {
                    in_list += 1;
                    if material == 0 {
                        paint += 1;
                        let ny = f.triangle.normal[1];
                        *histogram.entry((ny * 10.0).round() as i32).or_insert(0) += 1;
                        if ny > 0.9 {
                            paint_to_top += 1;
                        }
                    }
                }
                other => panic!("{}: unresolved face: {other:?}", c.name),
            }
        }
    }
    eprintln!("faces: {faces}, {in_list} in the list; paint {paint}");
    eprintln!("of the paint faces, {paint_to_top}/{paint} have an upward normal");
    let mut bins: Vec<(i32, usize)> = histogram.into_iter().collect();
    bins.sort();
    eprintln!("histogram of normal.y of the paint faces (bin = 0.1): {bins:?}");
    let strip: usize = cars.iter().map(|c| c.mesh.pre[7] as usize).sum();
    let is_model_all = std::env::var("LM24_CAR_LOD").ok().as_deref() == Some("all");
    if is_model_all {
        assert_eq!(faces, 51_350, "the WHOLE model (baseline: the shells stand off the body)");
    } else {
        assert_eq!(faces, strip, "faces of the LOD 0 strip (drawn when the car is close)");
    }
    let paint_in_file = cars.iter().any(|c| c.mesh.faces.iter().any(|f| f.index() == 0));
    assert!(paint_in_file, "material 0 exists in the file (the paint)");
    assert_eq!(in_list, faces, "all faces are in the list (the old index N is the last record)");
}

#[test]
fn plane_normal_match_with_face_geometry() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let mut total = 0usize;
    let mut agree = 0usize;
    let mut to_outside = 0usize;
    let mut to_inside = 0usize;
    let mut paint = 0usize;
    let mut laid_paint = 0usize;
    for c in &cars {
        for f in &c.mesh.faces {
            let first = f.first as usize;
            let Some(fv) = c.mesh.face_vertices.get(first..first + 3) else {
                continue;
            };
            let Some(p0) = c.mesh.vertex_f32(fv[0].position()) else {
                continue;
            };
            let Some(p1) = c.mesh.vertex_f32(fv[1].position()) else {
                continue;
            };
            let Some(p2) = c.mesh.vertex_f32(fv[2].position()) else {
                continue;
            };
            let u = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let w = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let g = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            let n = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
            if n < 1e-12 {
                continue;
            }
            let gn = [g[0] / n, g[1] / n, g[2] / n];
            total += 1;
            let p = f.normal();
            let dot = p[0] * gn[0] + p[1] * gn[1] + p[2] * gn[2];
            if dot.abs() > 0.9 {
                agree += 1;
                if dot > 0.0 {
                    to_outside += 1;
                } else {
                    to_inside += 1;
                }
            }
            if f.index() == 0 {
                paint += 1;
                if gn[1].abs() > 0.9 {
                    laid_paint += 1;
                }
            }
        }
    }
    eprintln!(
        "normals: {agree}/{total} agree with the geometry (outwards {to_outside}, inwards {to_inside})"
    );
    eprintln!("material 0 faces: {paint}, of which {laid_paint} nearly horizontal");
    assert!(total > 50_000, "faces with area: {total}");
    assert!(
        agree * 10 >= total * 9,
        "only {agree}/{total} normals agree with the geometry"
    );
    eprintln!(
        "NOTE: material 0 spreads over all directions, so it is not just the roof or bonnet"
    );
}

#[test]
fn material_textures_fit_in_lmcars_tex() {
    if skip() {
        return;
    }
    let root = root().expect("installation");
    let path = lm24_core::game_dir::cars_tex(&root);
    if !path.is_file() {
        eprintln!("[skip] no lmcars.tex");
        return;
    }
    let tex = CarTexFile::open(&path).expect("lmcars.tex");
    assert_eq!(tex.textures.len(), 99, "the 99 CarGroupNN");
    assert_eq!(tex.texture_count, 99);

    let cars = cars().expect("installation");
    let mut used = BTreeSet::new();
    let mut materials_with_key_color = 0usize;
    let mut total_materials = 0usize;
    for c in &cars {
        total_materials += c.materials.len();
        for m in &c.materials {
            let t = tex
                .textures
                .get(m.texture as usize)
                .unwrap_or_else(|| panic!("{}: texture {} outside the .tex", c.name, m.texture));
            assert!(t.width > 0 && t.height > 0, "{}: empty texture", c.name);
            used.insert(m.texture);
            if t.has_color_key() {
                materials_with_key_color += 1;
            }
        }
    }
    eprintln!("distinct textures used: {} of 99", used.len());
    eprintln!("materials: {total_materials}, with a colour key: {materials_with_key_color}");
    assert_eq!(total_materials, 3_356, "material records in the file (3307 + record 0 of each car)");
    let c0 = &cars[0];
    let m0 = c0.material(0).expect("material 0");
    let name0 = tex.textures[m0.texture as usize].name();
    eprintln!(
        "{}: material 0 → texture {} = {name0:?}",
        c0.name, m0.texture
    );
    assert!(name0.starts_with("CarGroup"), "name of the paint texture");
    let mode = lm24_engine::car::transparency_mode(&tex, m0.texture as usize);
    eprintln!("suggested mode for the paint: {mode:?}");
    assert!(matches!(
        mode,
        lm24_engine::car::TransparencyMode::Crop
            | lm24_engine::car::TransparencyMode::Opaque
    ));
}

#[test]
fn car_librea_chain_face_material_texture() {
    if skip() {
        return;
    }
    let root = root().expect("installation");
    let path = lm24_core::game_dir::cars_tex(&root);
    if !path.is_file() {
        eprintln!("[skip] no lmcars.tex");
        return;
    }
    let tex = CarTexFile::open(&path).expect("lmcars.tex");
    let cars = cars().expect("installation");
    assert_eq!(cars.len(), 49);

    assert_eq!(tex.textures[0].name(), "CarGroup99", "record 0 is CarGroup99 (descending names)");

    let mut seen = 0usize;
    for c in &cars {
        let n: u32 = c
            .name
            .chars()
            .filter(|ch| ch.is_ascii_digit())
            .collect::<String>()
            .parse()
            .unwrap_or_else(|_| panic!("{}: no number", c.name));
        assert!((1..=99).contains(&n), "{}: number outside 1..99", c.name);

        let used: BTreeSet<u16> = c.materials.iter().map(|m| m.texture).collect();
        let librea = (99 - n) as u16;
        assert_eq!(
            tex.textures[librea as usize].name(),
            format!("CarGroup{n}"),
            "{}: record {librea} should be CarGroup{n}",
            c.name
        );
        assert!(
            used.contains(&0),
            "{}: no material uses texture 0 (the shared one); used: {used:?}",
            c.name
        );
        assert!(
            used.contains(&librea),
            "{}: no material uses texture {librea} (CarGroup{n}); used: {used:?}",
            c.name
        );
        assert!(
            used.iter().all(|t| *t == 0 || *t == librea),
            "{}: textures other than {{0, {librea}}}: {used:?}",
            c.name
        );
        seen += 1;
    }
    assert_eq!(seen, 49);
    eprintln!("the 49 cars only use the CarGroup(n) of their number (index 99 − n) and the shared CarGroup99");
}

#[test]
fn pose_resolves_if_from_contact_in_a_real_track() {
    if skip() {
        return;
    }
    let cars = cars().expect("installation");
    let car = &cars[0];

    let root = root().expect("installation");
    let tracks = lm24_core::game_dir::tracks(&root);
    let Some(track) = tracks.first() else {
        eprintln!("[skip] no tracks installed");
        return;
    };
    let trk = TrkFile::open(&track.trk).expect("trk");
    let p = Track::from_trk(&trk);

    let mut triangles: Vec<GroundTriangle> = Vec::new();
    for c in &p.cells {
        triangles.extend(c.triangles.iter().copied());
    }
    assert!(!triangles.is_empty(), "the track has a mesh");

    let params = PoseParameters::from_car(car);
    let mut found = None;
    for t in triangles.iter().take(20_000) {
        let c = t.center();
        let node = InWorld::standing([c[0], c[1] + 0.01, c[2]]);
        let pose = car.resolve_pose(&node, &triangles, &params);
        if pose.wheels_in_ground == 4 {
            found = Some((t.face, c, pose));
            break;
        }
    }
    let (face, center, pose) =
        found.expect("no place on the track with all 4 wheels on the ground");

    eprintln!(
        "track {}: face {face}, centre {:?} → 4 contacts; mean {:?}",
        track.dir_name, center, pose.mean_value
    );
    assert_eq!(pose.wheels_in_ground, 4);
    assert_eq!(pose.flag, 1);
    assert_eq!(pose.wheels_in_air(), 0);
    for (i, c) in pose.wheels.iter().enumerate() {
        let n = c.normal;
        let p = c.point;
        let n2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
        assert!((n2 - 1.0).abs() < 0.05, "non-unit normal: {n:?}");
        assert!(p.iter().all(|v| v.is_finite()));
        assert!(
            (0.0..=pose.limit + 1e-6).contains(&c.travel),
            "travel {} outside [0, {}]",
            c.travel,
            pose.limit
        );
        let pos = car.wheels[i].position_q12;
        assert_eq!(c.location_fixing[0] as i32, pos[0], "wheel {i}: lateral");
        assert_eq!(c.location_fixing[2] as i32, pos[2], "wheel {i}: longitudinal");
        assert_eq!(
            c.location_fixing[1] as i32,
            pos[1] + c.travel_q12 as i32,
            "wheel {i}: height + travel"
        );
    }
    for k in 0..3 {
        let mn = pose.wheels.iter().map(|c| c.point[k]).fold(f32::MAX, f32::min);
        let mx = pose.wheels.iter().map(|c| c.point[k]).fold(f32::MIN, f32::max);
        assert!(
            pose.mean_value[k] >= mn - 1e-4 && pose.mean_value[k] <= mx + 1e-4,
            "mean outside the contacts in {k}"
        );
    }
    let center0 = pose.sprite_center(&car.wheels[0], 0);
    let af = car.wheels[0]
        .sprite
        .offset_to_outside(car.wheels[0].position_q12[0]);
    eprintln!("wheel 0: sprite at {center0:?} (offset {af:.5})");
    assert!(center0.iter().all(|v| v.is_finite()));
}

#[test]
fn headlight_faces_without_cull_follow_texture_color_key() {
    if skip() {
        return;
    }
    let root = root().expect("installation");
    let path = lm24_core::game_dir::cars_tex(&root);
    if !path.is_file() {
        eprintln!("[skip] no lmcars.tex");
        return;
    }
    let tex = CarTexFile::open(&path).expect("lmcars.tex");
    let cars = cars().expect("installation");

    let (mut total, mut with_key, mut cars_with, mut paint_cars) = (0usize, 0usize, 0usize, 0usize);
    let mut from_lmcar02 = 0usize;
    for c in &cars {
        let (from, until) = c.lod_strip(0);
        let mut n = 0usize;
        let mut paint = false;
        for t in &c.triangles()[from..until] {
            if !t.without_cull {
                continue;
            }
            n += 1;
            total += 1;
            let key = match c.texture(t.index) {
                TextureResolution::Index { texture, .. } => {
                    let key = tex
                        .textures
                        .get(texture as usize)
                        .map(|x| x.has_color_key())
                        .unwrap_or(false);
                    if texture == 0 {
                        paint = true;
                    }
                    key
                }
                other => panic!("{}: a without_cull face does not resolve: {other:?}", c.name),
            };
            let mode = lm24_engine::car::mode_per_key_color(Some(key));
            assert_eq!(
                mode == lm24_engine::car::TransparencyMode::Crop,
                key,
                "{}: key={key} but the mode is {mode:?}",
                c.name
            );
            if key {
                with_key += 1;
            }
            if c.name == "LMCAR02" {
                from_lmcar02 += 1;
                let z = (t.positions[0][2] + t.positions[1][2] + t.positions[2][2]) / 3.0;
                assert!(z > 0.05, "LMCAR02: the headlight face is at z = {z:.4} (expected at the front)");
            }
        }
        if n > 0 {
            cars_with += 1;
            if paint {
                paint_cars += 1;
            }
        }
    }
    eprintln!(
        "NOTE: {total} without_cull faces in the 49 cars; {with_key} use the livery (colour key ⇒ CUTOUT) and {n_paint} the paint (no key ⇒ opaque); {cars_with} cars have them ({paint_cars} with some on the paint)",
        n_paint = total - with_key
    );
    assert_eq!(from_lmcar02, 24, "the 24 headlight faces of LMCAR02");
    assert!(with_key > 0, "the headlight must mostly be cut out");
}
