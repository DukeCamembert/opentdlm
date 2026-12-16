//! Tests of the trackside objects (boards and walls) against the real files. They assert structure
//! and counts, never content; without the installation they pass with a note.
//!
//! Every object resolves a material inside the table of its own `.trk`, its texture id is in the
//! engine's range (`>= 99`), and its panels are upright rectangles inside the track.

use std::path::PathBuf;

use lm24_data::edge_objects::{
    corners, corners_in_world, boards, Camera, PROJECTION_SCALE,
};
use lm24_data::trk::TrkFile;
use lm24_data::trk_objects::{index_material, summary};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn track_trk_files() -> Option<Vec<PathBuf>> {
    let root = game_root()?;
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("Data")).ok()?.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !name.starts_with("track") {
            continue;
        }
        let trk = dir.join(format!("{name}.trk"));
        if trk.is_file() {
            out.push(trk);
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

#[test]
fn every_panel_resolves_material_with_an_engine_texture_id() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let (mut tracks, mut panels, mut with_2a) = (0usize, 0usize, 0usize);
    let mut textures = std::collections::BTreeSet::new();
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let mats = t.materials();
        assert!(!mats.is_empty(), "{}: no material table", p.display());
        let qs = boards(&t);
        assert!(!qs.is_empty(), "{}: no panels", p.display());
        for q in &qs {
            let m = index_material(q.material_index, &mats).unwrap_or_else(|| {
                panic!(
                    "{}: panel with material {} outside the table ({} records)",
                    p.display(),
                    q.material_index,
                    mats.len()
                )
            });
            assert_eq!(q.raw_color, m.color(), "{}: material colour", p.display());
            assert_eq!(q.second_texture, m.second_texture_id());
            assert_eq!(q.transparency_mode, m.raw[0x07]);
            let tex = q.texture.unwrap_or_else(|| {
                panic!("{}: panel without texture (material {})", p.display(), q.material_index)
            });
            assert!(
                tex >= 99,
                "{}: texture id {tex} outside the engine's range",
                p.display()
            );
            textures.insert(tex);
            if q.second_texture.is_some() {
                with_2a += 1;
            }
            panels += 1;
        }
        tracks += 1;
    }
    eprintln!(
        "NOTE: {tracks} tracks, {panels} panels, all with a material in the table and texture >= 99 ({} distinct ids; {with_2a} with a 2nd texture).",
        textures.len()
    );
}

#[test]
fn the_panels_are_the_objects_of_the_previous_module() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let r = summary(&t);
        let qs = boards(&t);
        assert_eq!(
            qs.len(),
            r.objects,
            "{}: panels {} vs objects {}",
            p.display(),
            qs.len(),
            r.objects
        );
        total += qs.len();
    }
    assert_eq!(
        total, 10047,
        "the total number of objects in the 14 `.trk`"
    );
}

#[test]
fn the_uvs_are_still_the_rectangle_of_the_object() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        for q in boards(&t) {
            let [u0, v0, u1, v1] = q.uv;
            assert!(
                (0.0..=1.0).contains(&u0)
                    && (0.0..=1.0).contains(&v0)
                    && (0.0..=1.0).contains(&u1)
                    && (0.0..=1.0).contains(&v1),
                "{}: UV outside [0,1]: {:?}",
                p.display(),
                q.uv
            );
            assert!(
                u1 >= u0 && v1 >= v0,
                "{}: inverted UV rectangle: {:?}",
                p.display(),
                q.uv
            );
        }
    }
}

#[test]
fn the_world_position_of_the_panels_is_inside_the_track_box() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut outside = 0usize;
    let mut total = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let qs = boards(&t);
        if qs.is_empty() {
            continue;
        }
        let (mut ymin, mut ymax) = (f32::MAX, f32::MIN);
        for m in t.cell_meshes() {
            for v in &m.vertices {
                let y = v[1] as f32 / 4096.0;
                ymin = ymin.min(y);
                ymax = ymax.max(y);
            }
        }
        let mut omin = f32::MAX;
        let mut omax = f32::MIN;
        for q in &qs {
            omin = omin.min(q.position[1]);
            omax = omax.max(q.position[1]);
        }
        assert!(
            omin >= ymin - 1e-4 && omax <= ymax + 1e-4,
            "{}: y of the panels {omin}..{omax} outside {ymin}..{ymax}",
            p.display()
        );

        let records = t.cell_records();
        let meshes = t.cell_meshes();
        let mut measured = 0usize;
        for q in &qs {
            let Some(m) = meshes.iter().find(|m| {
                records
                    .iter()
                    .find(|r| r.offset == m.record_offset)
                    .is_some_and(|r| r.row == q.cell[0] && r.col == q.cell[1])
            }) else {
                continue;
            };
            measured += 1;
            let y = q.position_raw_location[1];
            if y < m.bounds[2] || y > m.bounds[3] {
                outside += 1;
            }
        }
        total += measured;
        eprintln!(
            "NOTE {}: {} panels, {} with a cell box",
            p.display(),
            qs.len(),
            measured
        );
    }
    let fraction = outside as f64 / total.max(1) as f64;
    assert!(
        fraction < 0.25,
        "too many panels outside the box of their own cell: {outside}/{total} ({:.1}%)",
        fraction * 100.0
    );
    eprintln!(
        "NOTE: {outside}/{total} panels ({:.1}%) outside the `y` of their own cell box.",
        fraction * 100.0
    );
}

#[test]
fn the_four_corners_are_the_rectangle_of_the_drawer() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let t = TrkFile::open(root.join("Data/track02/track02.trk")).expect("track02.trk");
    let qs = boards(&t);

    let (min, max) = t.mesh_bounds().expect("track box");
    let center = [
        (min[0] + max[0]) as f32 / 8192.0,
        (min[1] + max[1]) as f32 / 8192.0,
        (min[2] + max[2]) as f32 / 8192.0,
    ];
    let cam = Camera::new(
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [center[0], center[1] + 5.0, center[2] - 60.0],
        PROJECTION_SCALE,
        [320.0, 240.0],
    );

    let mut n = 0usize;
    for q in &qs {
        let c = corners(q, &cam);
        if c.iter().any(|c| c.depth <= 1.0) {
            continue;
        }
        n += 1;
        let z = c[0].depth;
        assert!((z - c[2].depth).abs() < 1e-4, "the `z` of the top changed");
        let side_w = [c[1].screen[0] - c[0].screen[0], c[1].screen[1] - c[0].screen[1]];
        let side_h = [c[3].screen[0] - c[0].screen[0], c[3].screen[1] - c[0].screen[1]];
        let norm = |l: [f32; 2]| (l[0] * l[0] + l[1] * l[1]).sqrt();
        let k_z = PROJECTION_SCALE / z;
        assert!(
            (norm(side_w) - 2.0 * q.width * k_z).abs() < 1e-2,
            "width on screen: {} vs {}",
            norm(side_w),
            2.0 * q.width * k_z
        );
        assert!(
            (norm(side_h) - q.height * k_z).abs() < 1e-2,
            "height on screen: {} vs {}",
            norm(side_h),
            q.height * k_z
        );
        assert!(
            (side_w[0] * side_h[0] + side_w[1] * side_h[1]).abs() < 1e-2,
            "the sides are not orthogonal"
        );
        assert_eq!(c[0].uv, [q.uv[2], q.uv[3]]);
        assert_eq!(c[1].uv, [q.uv[0], q.uv[3]]);
        assert_eq!(c[2].uv, [q.uv[0], q.uv[1]]);
        assert_eq!(c[3].uv, [q.uv[2], q.uv[1]]);

        let w = corners_in_world(q, &cam);
        for (k, mm) in w.iter().enumerate() {
            let expected_y = if k < 2 { q.position[1] } else { q.top()[1] };
            assert!(
                (mm[1] - expected_y).abs() < 1e-2,
                "corner {k} in world space with y {} (expected {expected_y})",
                mm[1]
            );
        }
    }
    assert!(n > 100, "too few panels in front of the camera: {n}");
    eprintln!("NOTE: {n} panels of track02 in front of the camera, all orthogonal rectangles.");
}

#[test]
fn track02_has_the_1151_panels_measured_before() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let t = TrkFile::open(root.join("Data/track02/track02.trk")).expect("track02.trk");
    let qs = boards(&t);
    assert_eq!(qs.len(), 1151);
    assert_eq!(qs.len(), summary(&t).objects);
    assert_eq!(t.materials().len(), 153);
    let mats = t.materials();
    assert!(qs.iter().all(|q| q.texture.is_some_and(|x| x >= 99)));
    assert!(qs
        .iter()
        .all(|q| index_material(q.material_index, &mats).is_some()));
    let modes: std::collections::BTreeSet<u8> =
        qs.iter().map(|q| q.transparency_mode).collect();
    assert!(
        modes.iter().all(|m| *m <= 1),
        "unexpected modes in track02: {modes:?}"
    );
    assert!(modes.contains(&0), "track02 should have opaque panels");
}
