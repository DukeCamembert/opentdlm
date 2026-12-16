//! Tests of `.trk` against the real files. Without the installation they pass with a note.
//! `track02.trk` is the reference file: `n=39`, `m=42` and the grid at `0x2A3B3F`.

use std::path::PathBuf;

use lm24_data::trk::TrkFile;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

/// The `Data\trackNN\trackNN.trk` of the installation.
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
fn track02_matches_the_confirmed_layout() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let trk =
        TrkFile::open(root.join("Data/track02/track02.trk")).expect("track02.trk should open");

    assert_eq!(trk.dims, (39, 42));
    let names: Vec<&str> = trk.sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["TRACK02", "TRACK", "CAMERA0"]);

    assert_eq!(trk.grid_start, 0x2A3B3F, "start of the grid");
    assert_eq!(trk.grid_end, 0x2AB6B3, "end of the grid = start of the lights");
    assert_eq!(trk.lights_end, 0x2B5EC3, "end of the lights");
    assert_eq!(trk.table_start, 0x2B5EC3, "start of the table");
    assert_eq!(trk.table_end, 0x2B72C3, "end of the table");

    assert_eq!(trk.cells.len(), 39 * 42);
    assert_eq!(trk.data_cells(), 412);
    assert_eq!(trk.edge_count(), 33);

    assert_eq!(trk.light_flags, [42, 33, 17, 14, 37, 34, 38, 0]);
    assert!(trk.light_block(0).is_some());
    assert!(trk.light_block(6).is_some());
    assert!(trk.light_block(7).is_none());

    assert_eq!(trk.tail().len(), 58626);
    assert_eq!(&trk.tail()[0..4], &33u32.to_le_bytes());
    assert_eq!(&trk.tail()[4..8], &19u32.to_le_bytes());
}

#[test]
fn a_hand_decoded_cell_matches() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let trk =
        TrkFile::open(root.join("Data/track02/track02.trk")).expect("track02.trk should open");
    let cell = trk
        .cells
        .iter()
        .find(|c| c.offset == 0x2A3BC0)
        .expect("there should be a cell at 0x2A3BC0");
    assert!(!cell.empty);
    assert_eq!(cell.counts, [0, 0, 0, 0, 2]);
    assert_eq!(cell.edges, vec![[0, 29, 65, 0], [0, 29, 66, 2]]);
}

#[test]
fn list_entries_are_u16_pairs() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let trk =
        TrkFile::open(root.join("Data/track02/track02.trk")).expect("track02.trk should open");
    let mut entries = 0usize;
    let mut min = u16::MAX;
    let mut max = 0u16;
    for c in &trk.cells {
        for l in &c.lists {
            for &(a, b) in l {
                entries += 1;
                min = min.min(a).min(b);
                max = max.max(a).max(b);
            }
        }
    }
    assert_eq!(entries, 22728 / 4);
    assert_eq!((min, max), (0, 219));
}

#[test]
fn mesh_face_planes_are_unit_normals() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let target = 4096.0f64 * 4096.0;
    let mut total_tri = 0usize;
    let mut total_fv = 0usize;
    let mut cells_with_tri = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        for me in t.cell_meshes() {
            if me.faces.is_empty() {
                continue;
            }
            cells_with_tri += 1;
            total_tri += me.faces.len();
            total_fv += me.face_vertices.len();

            assert!(
                me.faces
                    .iter()
                    .all(|f| f.first + 3 <= me.face_vertices.len()),
                "{}: triangle outside the list of face vertices",
                p.display()
            );
            assert_eq!(me.triangles().len(), me.faces.len());

            for f in &me.faces {
                let n = f.plane;
                let norm2 = (n[0] as f64).powi(2) + (n[1] as f64).powi(2) + (n[2] as f64).powi(2);
                assert!(
                    (norm2 / target - 1.0).abs() < 0.02,
                    "{}: normal not unit length {:?} (|n|²={norm2}, target {target})",
                    p.display(),
                    n
                );
            }
            for v in &me.face_vertices {
                for u in v.uv {
                    assert!(
                        u.is_finite() && (-1e3..=1e3).contains(&u),
                        "{}: strange value in the face vertex ({u})",
                        p.display()
                    );
                }
            }
        }
    }
    eprintln!(
        "NOTE: {total_tri} triangles in {cells_with_tri} cells and {total_fv} face vertices in the {} files.",
        files.len()
    );
    assert!(total_tri > 0);
}

#[test]
fn track02_mesh_faces_match_the_hand_decode() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let t = TrkFile::open(root.join("Data/track02/track02.trk")).expect("track02.trk should open");
    let meshes = t.cell_meshes();
    let total_tri: usize = meshes.iter().map(|m| m.faces.len()).sum();
    let total_fv: usize = meshes.iter().map(|m| m.face_vertices.len()).sum();
    assert_eq!(total_tri, 25601, "triangles in track02");
    assert!(total_fv >= total_tri * 3, "face vertices in track02");

    let first = meshes.first().expect("there should be meshes");
    assert_eq!(first.record_offset, 0x418C);
    assert_eq!(first.vertex_count, 6);
    assert_eq!(first.bounds, [1088, 5127, -11772, -8906, -194, 4551]);
    assert_eq!(first.faces.len(), 4);
    assert_eq!(first.faces[0].first, 0);
    assert_eq!(first.faces[1].first, 3);
    assert_eq!(first.faces[2].first, 6);
    assert_eq!(first.faces[3].first, 9);
    assert_eq!(first.faces[0].plane, [-3277, 163, -2453, -3963]);
    assert_eq!(first.face_vertices.len(), 12);
    assert_eq!(first.face_vertices[0].position, 0);
    assert_eq!(first.triangles().len(), 4);
}

#[test]
fn every_track_trk_parses_or_fails_cleanly() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut ok = 0usize;
    let mut gaps = Vec::new();
    for p in &files {
        match TrkFile::open(p) {
            Ok(t) => {
                ok += 1;
                let (n, m) = t.dims;
                assert!(n > 0 && m > 0 && n <= 0x4E && m <= 0x4E);
                assert!(t.grid_start < t.grid_end, "{}: empty grid", p.display());
                assert!(t.lights_end >= t.lights_start);
                assert!(
                    t.table_end <= t.bytes().len(),
                    "{}: table outside the file",
                    p.display()
                );
                assert_eq!(t.cells.len(), (n * m) as usize);
            }
            Err(e) => gaps.push(format!("{}: {e}", p.display())),
        }
    }
    eprintln!(
        "NOTE: {ok}/{} track .trk files parsed.{}",
        files.len(),
        if gaps.is_empty() {
            String::new()
        } else {
            format!("\n  failures:\n   - {}", gaps.join("\n   - "))
        }
    );
    assert!(ok > 0, "expected at least one parsed .trk");
}

#[test]
fn cell_records_cover_the_grid() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let (n, m) = t.dims;
        let records = t.cell_records();

        assert_eq!(
            records.len(),
            (n * m) as usize,
            "{}: number of cell records",
            p.display()
        );

        let mut seen = std::collections::HashSet::new();
        for (k, r) in records.iter().enumerate() {
            assert_eq!(
                (r.row, r.col),
                ((k as u32) / m, (k as u32) % m),
                "{}: record {k} out of order",
                p.display()
            );
            assert!(seen.insert((r.row, r.col)), "{}: repeated position", p.display());
            assert!(r.row < n, "{}: row {} outside the grid ({n})", p.display(), r.row);
            assert!(r.col < m, "{}: column {} outside the grid ({m})", p.display(), r.col);
            assert_eq!(
                r.name,
                lm24_data::trk::cell_label(r.col, r.row),
                "{}: name of record {k}",
                p.display()
            );
            assert_eq!(t.bytes()[r.offset], 0x01);
            assert!(r.payload.start <= r.payload.end);
            assert!(r.payload.end <= t.bytes().len());
        }
    }
}

#[test]
fn face_vertex_uvs_are_a_duplicated_pair_in_tiles() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let (mut total, mut equal, mut mult) = (0usize, 0usize, 0usize);
        for r in t.cell_records() {
            let Some(m) = r.mesh(t.bytes()) else { continue };
            for fv in &m.face_vertices {
                total += 1;
                if fv.uv[0] == fv.uv[2] && fv.uv[1] == fv.uv[3] {
                    equal += 1;
                }
                if (fv.uv[0] * 512.0).fract() == 0.0 && (fv.uv[1] * 512.0).fract() == 0.0 {
                    mult += 1;
                }
            }
        }
        assert!(total > 0, "{}: no face vertices", p.display());
        assert!(
            equal * 1000 >= total * 999,
            "{}: only {equal}/{total} vertices with the `uv` pair duplicated",
            p.display()
        );
        assert!(
            mult * 1000 >= total * 999,
            "{}: only {mult}/{total} vertices with `uv` in multiples of 1/512",
            p.display()
        );
    }
}

#[test]
fn mesh_column_field_confirms_the_grid_order() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let mut residues = std::collections::BTreeSet::new();
        let mut n = 0usize;
        for r in t.cell_records() {
            let Some(me) = r.mesh(t.bytes()) else { continue };
            residues.insert(me.unknown0 as i64 - r.col as i64 * 0x2000);
            n += 1;
        }
        assert!(n > 0, "{}: no mesh", p.display());
        assert_eq!(
            residues.len(),
            1,
            "{}: the residue `unknown0 − column×0x2000` should be a single constant, got {:?}",
            p.display(),
            residues
        );
    }
}

#[test]
fn cell_label_is_lossy_above_index_48() {
    use lm24_data::trk::label_char;
    assert_eq!(label_char(0), '0');
    assert_eq!(label_char(9), '9');
    assert_eq!(label_char(17), 'A');
    assert_eq!(label_char(48), '`');
    assert_eq!(label_char(49), 'A');
    assert_eq!(label_char(74), 'Z');
    assert_eq!(label_char(77), '}');
    assert_eq!(label_char(17), label_char(49));

    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let (n, m) = t.dims;
        let distinct: std::collections::BTreeSet<String> =
            t.cell_records().into_iter().map(|r| r.name).collect();
        let fold = (0..n).any(|r| (49..=74).contains(&r))
            || (0..m).any(|c| (49..=74).contains(&c));
        assert_eq!(
            distinct.len() == (n * m) as usize,
            !fold,
            "{}: unique names={} with grid {n}×{m}",
            p.display(),
            distinct.len()
        );
    }
}

#[test]
fn cell_meshes_match_the_data_cells() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total_meshes = 0usize;
    let mut total_vertices = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let meshes = t.cell_meshes();
        assert_eq!(
            meshes.len(),
            t.data_cells(),
            "{}: cells with a mesh vs cells with data",
            p.display()
        );
        for me in &meshes {
            assert!(me.vertex_count > 0);
            assert_eq!(me.vertices.len(), me.vertex_count);
            for v in &me.vertices {
                for c in v {
                    assert!(
                        (-32768..=32767).contains(c),
                        "{}: vertex outside i16 ({c})",
                        p.display()
                    );
                }
            }
        }
        total_meshes += meshes.len();
        total_vertices += meshes.iter().map(|m| m.vertex_count).sum::<usize>();
    }
    eprintln!(
        "NOTE: {} cells with a mesh and {total_vertices} vertices in the {} files.",
        total_meshes,
        files.len()
    );
    assert!(total_meshes > 0);
}

#[test]
fn track02_cell_records_have_the_expected_offsets() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let t = TrkFile::open(root.join("Data/track02/track02.trk")).expect("track02.trk should open");
    let records = t.cell_records();
    assert_eq!(records.len(), 39 * 42);

    let first = &records[0];
    assert_eq!(first.name, "Z0-X0-T");
    assert_eq!(first.offset, 0x3CCA);
    assert_eq!((first.row, first.col), (0, 0));

    let with_mesh: Vec<_> = records.iter().filter_map(|r| r.mesh(t.bytes())).collect();
    assert_eq!(with_mesh.len(), 412);
    assert_eq!(with_mesh[0].record_offset, 0x418C);
    assert_eq!(with_mesh[0].vertex_count, 6);
    assert_eq!(with_mesh[0].vertices[0], [1103, -8906, 4551]);

    let (min, max) = t.mesh_bounds().expect("there should be meshes");
    assert_eq!(min, [-11976, -16352, -11999]);
    assert_eq!(max, [12067, -4135, 11770]);
}
