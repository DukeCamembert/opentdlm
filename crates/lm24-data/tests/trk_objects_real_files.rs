//! Tests of the objects in the `.trk` cells against the real files. They assert structure and
//! counts, never content; without the installation they pass with a note.
//!
//! 1. the walk of a cell's mesh data closes with a single deviation (12 bytes) in every cell
//!    with data of the 14 `.trk`;
//! 2. the object list has exactly `k × 0x24` bytes;
//! 3. every material index is inside the track's table.

use std::path::PathBuf;

use lm24_data::trk::TrkFile;
use lm24_data::trk_objects::{
    face_material_index, index_material, walk_cell, summary,
    MESH_TRAILING_SUFFIX,
};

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
fn every_cell_of_the_14_tracks_closes_with_a_single_delta() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total_cells = 0usize;
    let mut total_objects = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let bytes = t.bytes();
        let mut deltas: std::collections::BTreeMap<usize, usize> = Default::default();
        let mut empty = 0usize;
        for rec in t.cell_records() {
            match walk_cell(bytes, &rec) {
                Some(q) => {
                    *deltas.entry(q.suffix).or_default() += 1;
                    total_objects += q.n_objects();
                    total_cells += 1;
                }
                None => empty += 1,
            }
        }
        assert_eq!(
            deltas.len(),
            1,
            "{}: the walk should end in a single deviation, got {:?}",
            p.display(),
            deltas
        );
        assert_eq!(
            deltas.get(&MESH_TRAILING_SUFFIX).copied(),
            Some(t.data_cells()),
            "{}: every cell with data must close at {MESH_TRAILING_SUFFIX}",
            p.display()
        );
        assert_eq!(
            empty,
            t.cells.len() - t.data_cells(),
            "{}: the number of cells without a walk should be that of the cells without data",
            p.display()
        );
    }
    assert_eq!(total_cells, 7742, "the total of cells with data in the 14");
    eprintln!(
        "NOTE: {total_cells} cells with data in {} files, {total_objects} objects, single deviation {MESH_TRAILING_SUFFIX} B.",
        files.len()
    );
}

#[test]
fn the_object_list_is_exactly_k_times_36_bytes() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let bytes = t.bytes();
        for rec in t.cell_records() {
            let Some(q) = walk_cell(bytes, &rec) else {
                continue;
            };
            assert_eq!(
                q.n_objects() as i64,
                q.k,
                "{}: k read and objects stored",
                p.display()
            );
            assert!(
                q.start_objects + q.n_objects() * 36 <= q.end,
                "{}: the list does not fit in the walk",
                p.display()
            );
            assert!(q.end <= rec.payload.end, "{}: walk outside the cell", p.display());
            assert!(q.k >= 0 && q.k <= 0x7FFF, "{}: k outside i16", p.display());
        }
    }
}

#[test]
fn every_material_index_fits_the_material_table() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut tracks = 0usize;
    let mut faces = 0usize;
    let mut objects = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let mats = t.materials();
        assert!(!mats.is_empty(), "{}: no material table", p.display());
        let r = summary(&t);
        assert_eq!(
            r.faces_outside_table,
            0,
            "{}: {} faces with an index outside 0..{}",
            p.display(),
            r.faces_outside_table,
            mats.len()
        );
        assert_eq!(
            r.objects_outside_table,
            0,
            "{}: {} objects with an index outside 0..{}",
            p.display(),
            r.objects_outside_table,
            mats.len()
        );
        assert_eq!(
            r.max_face_index,
            mats.len() as i32 - 1,
            "{}: the faces should use the last material",
            p.display()
        );
        for rec in t.cell_records() {
            let Some(q) = walk_cell(t.bytes(), &rec) else {
                continue;
            };
            for o in &q.objects {
                let idx = o.material_index();
                let m = index_material(idx, &mats)
                    .unwrap_or_else(|| panic!("{}: object with material {idx}", p.display()));
                assert_eq!(m, &mats[idx as usize]);
                objects += 1;
            }
            if let Some(m) = rec.mesh(t.bytes()) {
                for f in &m.faces {
                    let idx = face_material_index(f);
                    assert!(
                        index_material(idx, &mats).is_some(),
                        "{}: face with material {idx}",
                        p.display()
                    );
                    faces += 1;
                }
            }
        }
        tracks += 1;
    }
    eprintln!(
        "NOTE: {tracks} tracks, {faces} triangles and {objects} objects, all with the material index inside the table."
    );
}

#[test]
fn the_object_uvs_are_a_rectangle_inside_the_tile() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let r = summary(&t);
        assert_eq!(r.objects_uv_outside, 0, "{}: UVs outside [0,1]", p.display());
        assert_eq!(
            r.objects_uv_inverted,
            0,
            "{}: inverted UV rectangle",
            p.display()
        );
        if r.objects > 0 {
            assert!(r.uv_min > 0.0 && r.uv_max < 1.0, "{}: UVs without inset", p.display());
        }
    }
}

#[test]
fn track02_has_the_1151_objects_measured_before() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let t = TrkFile::open(root.join("Data/track02/track02.trk")).expect("track02.trk");
    let r = summary(&t);
    assert_eq!(r.cells, 412);
    assert_eq!(r.objects, 1151);
    assert_eq!(r.suffixes, vec![(12, 412)]);
    assert_eq!(r.without_closing, 0);
    assert_eq!(r.faces_outside_table, 0);
    assert_eq!(r.objects_outside_table, 0);
    assert_eq!(t.materials().len(), 153);
    assert_eq!(r.max_face_index, 152);
    assert_eq!(r.objects_uv_outside, 0);
    assert_eq!(r.objects_uv_inverted, 0);
    assert!(r.k_distinct.len() > 5, "k: {:?}", r.k_distinct);
}
