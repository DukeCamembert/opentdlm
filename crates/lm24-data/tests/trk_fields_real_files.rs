//! Tests of the remaining `.trk` fields (`lm24_data::trk_fields`) against the real files of the 14
//! tracks. Without the installation they pass with a note.

use std::path::PathBuf;

use lm24_data::trk::TrkFile;
use lm24_data::trk_fields::{
    cell_lists_stats, face_fields, palette_entries_needed, palette_records,
    walk_cell_mesh, LIGHT_IMAGE_WIDTH,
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
fn color_palette_has_largest_index_size() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut cells = 0usize;
    let mut equal = 0usize;
    let mut inside = 0usize;
    let mut with_records = 0usize;
    for path in &files {
        let trk = TrkFile::open(path).expect("open the .trk");
        let records = trk.cell_records();
        for rec in &records {
            let Some(mesh) = rec.mesh(trk.bytes()) else {
                continue;
            };
            let fields = walk_cell_mesh(trk.bytes(), rec).expect("the walk should close");
            cells += 1;
            let needed = palette_entries_needed(&mesh);
            if needed == fields.counts.palette_size as usize {
                equal += 1;
            }
            let recs = palette_records(trk.bytes(), &fields);
            if !recs.is_empty() {
                with_records += 1;
            }
            if recs.iter().all(|r| (r.index as u32) < fields.counts.palette_size) {
                inside += 1;
            }
        }
    }
    assert!(cells > 7000, "expected thousands of cells, got {cells}");
    assert_eq!(
        equal, cells,
        "the palette size (c48) should always be the largest colour index + 1"
    );
    assert_eq!(
        inside, cells,
        "all indices of the colour records should be inside the palette"
    );
    assert!(
        with_records > 0,
        "expected cells with colour records (>0); got {with_records} of {cells}"
    );
    eprintln!("NOTE: {cells} cells, {with_records} with colour records");
}

#[test]
fn crossing_closes_12_bytes_before_payload_end() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut cells = 0usize;
    for path in &files {
        let trk = TrkFile::open(path).expect("open the .trk");
        for rec in &trk.cell_records() {
            let Some(_) = rec.mesh(trk.bytes()) else {
                continue;
            };
            let fields = walk_cell_mesh(trk.bytes(), rec).expect("the walk should close");
            assert!(
                fields.end <= rec.payload.end,
                "{}: the walk went past the end of the payload",
                path.display()
            );
            assert_eq!(
                rec.payload.end - fields.end,
                12,
                "{}: Δ should be 12 bytes",
                path.display()
            );
            cells += 1;
        }
    }
    assert!(cells > 7000, "expected thousands of cells, got {cells}");
    eprintln!("NOTE: {cells} cells, all with Δ = 12");
}

#[test]
fn field_before_count_and_column_coordinate() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for path in &files {
        let trk = TrkFile::open(path).expect("open the .trk");
        let (n, m) = trk.dims;
        let mut residues = std::collections::BTreeSet::new();
        let mut pairs = 0usize;
        let records = trk.cell_records();
        for (k, rec) in records.iter().enumerate() {
            let Some(mesh) = rec.mesh(trk.bytes()) else {
                continue;
            };
            residues.insert(lm24_data::trk_fields::column_residual(&mesh, rec.col));
            let Some(next) = records.get(k + 1) else {
                continue;
            };
            if rec.col + 1 < m && rec.row < n && next.row == rec.row && next.col == rec.col + 1 {
                if let Some(v) = next.mesh(trk.bytes()) {
                    assert_eq!(
                        v.unknown0 - mesh.unknown0,
                        0x2000,
                        "{}: the step per column should be 0x2000",
                        path.display()
                    );
                    pairs += 1;
                }
            }
        }
        assert_eq!(
            residues.len(),
            1,
            "{}: expected a single residue per track, got {:?}",
            path.display(),
            residues
        );
        assert!(pairs > 0, "{}: no column/column+1 pair measured", path.display());
    }
}

#[test]
fn lights_has_size_and_flags_measures() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut blocks = 0usize;
    for path in &files {
        let trk = TrkFile::open(path).expect("open the .trk");
        assert_eq!(
            trk.light_flags,
            [42, 33, 17, 14, 37, 34, 38, 0],
            "{}: light flags different from those measured",
            path.display()
        );
        for i in 0..lm24_data::trk::LIGHT_COUNT {
            if let Some(b) = trk.light_block(i) {
                assert_eq!(b.len() % LIGHT_IMAGE_WIDTH, 0);
                blocks += 1;
            }
        }
    }
    assert_eq!(blocks, 7 * files.len(), "expected 7 blocks per track");
}

#[test]
fn face_sub_fields_match_with_measured() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut faces = 0usize;
    let mut d_outside = 0usize;
    let mut normal_ok = 0usize;
    for path in &files {
        let trk = TrkFile::open(path).expect("open the .trk");
        for mesh in trk.cell_meshes() {
            for f in &mesh.faces {
                let ff = face_fields(f);
                assert_eq!(ff.at_0xc & 0xFF, 0, "{}: byte +0xC should be 0", path.display());
                assert!(ff.code_material() < 0x20);
                let n2 = f.plane[0] as i64 * f.plane[0] as i64
                    + f.plane[1] as i64 * f.plane[1] as i64
                    + f.plane[2] as i64 * f.plane[2] as i64;
                if (4096i64 * 4096 * 95 / 100..=4096 * 4096 * 105 / 100).contains(&n2) {
                    normal_ok += 1;
                }
                if f.plane[3].unsigned_abs() > 4096 {
                    d_outside += 1;
                }
                faces += 1;
            }
        }
    }
    assert!(faces > 300_000, "expected > 300,000 faces, got {faces}");
    assert_eq!(normal_ok, faces, "the plane normal should be unit length in all");
    assert!(
        d_outside > 0,
        "the 4th i16 should exceed ±4096 in some faces (it is not a normalised distance)"
    );
    eprintln!("NOTE: {faces} faces; {d_outside} com |d| > 4096");
}

#[test]
fn four_lists_exist_and_has_known_gama() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total = 0usize;
    for path in &files {
        let trk = TrkFile::open(path).expect("open the .trk");
        let s = cell_lists_stats(&trk);
        assert!(s.entries > 0, "{}: no entries in the lists", path.display());
        assert!(s.max >= s.min);
        total += s.entries;
    }
    assert!(total > 50_000, "expected > 50,000 entries, got {total}");
    eprintln!("NOTE: {total} entries in the 4 lists of the 14 tracks");
}
