//! Tests of the car body layout (`lmcars.trk`) against the real file. Without the installation they
//! pass with a note.
//!
//! The wheel part closes by construction: `146 = 8 + 1 + 32 + 1 + 104`, the step between the 4
//! parts is `146` and the last one ends exactly at the end of the section data (48 of the 49 cars).

use std::path::PathBuf;

use lm24_data::lmcars::{scan_car_sections, CarSectionKind};
use lm24_data::lmcars_body::{
    body_header_matches_wheel, car_payload_range, find_wheel_parts, parse_body,
    parse_car_body, walk_mesh_layout, wheel_invariants, BODY_MESH_PREFIX,
    BODY_PAYLOAD_OFF, BODY_TYPE, FIXED_ONE, TAG_E2, WHEEL_DATA_LEN, WHEEL_DATA_OFF,
    WHEEL_DATA_WITH_TYPE, WHEEL_GENRE, WHEEL_GENRE_OFF, WHEEL_NAME_LEN, WHEEL_NAME_OFF,
    WHEEL_NUMBER_OFF, WHEEL_PART_LEN, WHEEL_TYPE, WHEEL_TYPE_OFF,
};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn lmcars_trk() -> Option<PathBuf> {
    let p = game_root()?.join("Data/lmcars/lmcars.trk");
    p.is_file().then_some(p)
}

#[test]
fn the_wheel_part_size_accounts_exactly() {
    assert_eq!(WHEEL_PART_LEN, 0x92);
    assert_eq!(WHEEL_DATA_OFF, 0x2A);
    assert_eq!(WHEEL_DATA_LEN, 0x68);
    assert_eq!(WHEEL_DATA_WITH_TYPE, 105);
    assert_eq!(
        WHEEL_PART_LEN,
        8 + 1 + WHEEL_NAME_LEN + 1 + WHEEL_DATA_LEN,
        "8 (u64) + 1 (kind) + 32 (name) + 1 (type) + 104 (payload)"
    );
    assert_eq!(WHEEL_NUMBER_OFF, 0x00);
    assert_eq!(WHEEL_GENRE_OFF, 0x08);
    assert_eq!(WHEEL_NAME_OFF, 0x09);
    assert_eq!(WHEEL_TYPE_OFF, 0x29);
}

#[test]
fn every_body_has_four_wheel_parts_of_146_bytes() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let bodies: Vec<_> = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::Body)
        .collect();
    assert_eq!(bodies.len(), 49, "BODY sections");

    let mut pieces = 0usize;
    let mut canonical = 0usize;
    let mut numbered = 0usize;
    let mut with_4_names = 0usize;
    let mut exact_step = 0usize;
    let mut lat_ok = 0usize;
    let mut lon_ok = 0usize;
    for body in &bodies {
        let parts = find_wheel_parts(&b, body.data_offset, body.data_end);
        let inv = wheel_invariants(&parts, body.data_end);
        pieces += inv.parts;
        canonical += inv.canonical;
        numbered += inv.numbers_are_1_4;
        with_4_names += inv.names_are_4;
        exact_step += inv.step_is_146;
        lat_ok += inv.lateral_sign_ok;
        lon_ok += inv.longitudinal_sign_ok;
    }
    assert_eq!(pieces, 196, "49 cars × 4 wheels");
    assert_eq!(
        canonical, 196,
        "canonical signature (4096/UVs/0xE2/8 zeros)"
    );
    assert_eq!(numbered, 49, "cars with the wheels numbered 1..4");
    assert_eq!(with_4_names, 49, "cars with the 4 names");
    assert_eq!(
        exact_step, 48,
        "cars with the 146 B step and an exact end (the last one has extra bytes)"
    );
    assert_eq!(lon_ok, 196, "longitudinal sign");
    assert_eq!(lat_ok, 184, "lateral sign (12 measured exceptions)");

    eprintln!(
        "NOTE: 196 parts of {WHEEL_PART_LEN} B; {canonical} canonical; {exact_step}/49 with an exact end; lateral {lat_ok}/196, longitudinal {lon_ok}/196."
    );
}

#[test]
fn first_car_wheel_layout_is_the_measured_one() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let body = secs
        .iter()
        .find(|s| s.kind == CarSectionKind::Body)
        .expect("there is a BODY");

    assert_eq!(body.name_offset, 0x3999);
    assert_eq!(body.data_offset, 0x3999 + 0x40, "offset of lmcars.rs");
    assert_eq!(body.data_end, 0x1BDF8);

    let parts = find_wheel_parts(&b, body.data_offset, body.data_end);
    assert_eq!(parts.len(), 4);
    let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["FLWHEEL", "BLWHEEL", "FRWHEEL", "BRWHEEL"]);
    assert_eq!(parts[0].offset, 0x1BBB0);
    assert_eq!(b[parts[0].offset + WHEEL_TYPE_OFF], WHEEL_TYPE);
    assert_eq!(parts[3].offset, 0x1BBB0 + 3 * WHEEL_PART_LEN);
    assert_eq!(parts[3].offset + WHEEL_PART_LEN, body.data_end);
    assert_eq!(body.data_end - parts[0].offset, 4 * WHEEL_PART_LEN);
    assert_eq!(parts[0].offset - body.data_offset, 98_775);

    for p in &parts {
        assert_eq!(p.scales(), [FIXED_ONE; 3], "{}", p.name);
        assert!(
            p.uvs().iter().all(|v| (0.0..=1.0).contains(v)),
            "{}",
            p.name
        );
        assert_eq!(p.tag(), TAG_E2, "{}", p.name);
        assert!(p.is_canonical(), "{}", p.name);
    }
    assert!(parts.iter().all(|p| p.uvs() == parts[0].uvs()));
    assert!(parts.iter().all(|p| p.scales() == parts[0].scales()));
    assert!(parts.iter().all(|p| p.wheel_134() == 55));
    let r136: Vec<i16> = parts.iter().map(|p| p.wheel_136()).collect();
    assert_eq!(r136, [-18, -35, -18, -35]);
}

#[test]
fn body_record_is_measured_but_not_decoded() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let bodies: Vec<_> = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::Body)
        .collect();

    let mut kinds = std::collections::BTreeMap::new();
    let mut header_ok = 0usize;
    let mut sizes = Vec::new();
    let mut car_sizes = Vec::new();
    for body in &bodies {
        let rec = parse_body(&b, body.name_offset, body.data_end)
            .unwrap_or_else(|e| panic!("{}: {e}", body.name));
        *kinds.entry(rec.kind).or_insert(0usize) += 1;
        assert_eq!(rec.genre, WHEEL_GENRE, "{} : kind", body.name);
        assert_eq!(rec.payload_offset, body.name_offset + BODY_PAYLOAD_OFF);
        if body_header_matches_wheel(&b, &rec) {
            header_ok += 1;
        }
        sizes.push(rec.payload_len());
        let (from, to) = car_payload_range(&b, &rec);
        car_sizes.push(to - from);
    }
    assert_eq!(
        kinds.get(&BODY_TYPE),
        Some(&49usize),
        "the BODY type is 0x03 in all 49"
    );
    assert_eq!(header_ok, 49, "0x30 B header shaped like the wheel's");
    sizes.sort_unstable();
    assert_eq!(sizes[0], 88_910, "smallest section payload");
    assert_eq!(sizes[48], 106_592, "largest section payload");
    car_sizes.sort_unstable();
    assert_eq!(car_sizes[0], 88_910 - 4 * WHEEL_PART_LEN, "smallest body");
    assert_eq!(car_sizes[48], 106_592 - 4 * WHEEL_PART_LEN, "largest body");

    let first = bodies[0];
    let rec = parse_body(&b, first.name_offset, first.data_end).unwrap();
    assert_eq!(rec.payload_offset, 0x39BA);
    assert_eq!(rec.payload_len(), 99_390);
    assert_eq!(first.data_offset - rec.payload_offset, 0x1F);
    let (from, to) = car_payload_range(&b, &rec);
    assert_eq!((from, to), (0x39BA, 0x1BBB0));
    assert_eq!(to - from, 98_806, "the body of the 1st car");
}

#[test]
fn the_full_mesh_layout_closes_the_body_on_all_49_cars() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let bodies: Vec<_> = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::Body)
        .collect();
    assert_eq!(bodies.len(), 49, "BODY sections");

    let mut deltas: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
    let mut without_closing = Vec::new();
    for body in &bodies {
        let rec = parse_body(&b, body.name_offset, body.data_end).unwrap();
        let (from, to) = car_payload_range(&b, &rec);
        let mut closed = false;
        for d in 0..0x80usize {
            let at = from + d;
            if at >= to {
                break;
            }
            if let Some(w) = walk_mesh_layout(&b, at, true, to) {
                if w.end == to {
                    *deltas.entry(d).or_insert(0) += 1;
                    closed = true;
                }
            }
        }
        if !closed {
            without_closing.push(body.name.clone());
        }
    }
    assert_eq!(
        deltas.get(&BODY_MESH_PREFIX).copied(),
        Some(49),
        "the 49 bodies close at `payload + {BODY_MESH_PREFIX}`"
    );
    assert_eq!(deltas.len(), 1, "only one offset closes: {deltas:?}");
    assert!(without_closing.is_empty(), "bodies that do not close: {without_closing:?}");
    eprintln!(
        "NOTE: 49/49 bodies close the mesh at `payload + {BODY_MESH_PREFIX}` ({:#X}); no other offset from 0 to 0x80 closes.",
        BODY_MESH_PREFIX
    );
}

#[test]
fn mesh_walk_gives_a_single_delta_on_track_cells() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let path = root.join("Data/track02/track02.trk");
    if !path.is_file() {
        eprintln!("NOTE: track02.trk not found; test skipped.");
        return;
    }
    let b = std::fs::read(&path).expect("read track02.trk");
    let trk = lm24_data::trk::TrkFile::parse(b).expect("parse track02");
    let bytes = trk.bytes();
    let recs = trk.cell_records();
    assert_eq!(recs.len(), 1638, "cell records of track02");

    let mut deltas: std::collections::BTreeMap<i64, usize> = std::collections::BTreeMap::new();
    for rec in &recs {
        let at = rec.payload.start + lm24_data::trk::MESH_COUNT_OFFSET;
        let end = rec.payload.end.min(bytes.len());
        if let Some(w) = walk_mesh_layout(bytes, at, false, end) {
            *deltas.entry(w.end as i64 - end as i64).or_insert(0) += 1;
        }
    }
    assert_eq!(
        deltas.get(&-12).copied(),
        Some(412),
        "412 cells complete the walk and end 12 B before the end"
    );
    assert_eq!(deltas.len(), 1, "single deviation: {deltas:?}");
    eprintln!(
        "NOTE: in track02, 412 cells complete the walk and ALL end 12 B before the end (the suffix of the cell branch)."
    );
}

#[test]
fn the_body_mesh_is_car_geometry() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let bodies: Vec<_> = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::Body)
        .collect();

    let (mut vmin, mut vmax) = (usize::MAX, 0usize);
    let (mut fmin, mut fmax) = (usize::MAX, 0usize);
    let mut normal = 0usize;
    let mut normal_ok = 0usize;
    let mut uv_pairs = 0usize;
    let mut uv_total = 0usize;
    let mut tris = 0usize;
    let mut box_matches = 0usize;
    for body in &bodies {
        let rec = parse_body(&b, body.name_offset, body.data_end).unwrap();
        let (_tr, mesh) = parse_car_body(&b, &rec).expect("the body mesh closes");
        vmin = vmin.min(mesh.vertices.len());
        vmax = vmax.max(mesh.vertices.len());
        fmin = fmin.min(mesh.faces.len());
        fmax = fmax.max(mesh.faces.len());
        assert_eq!(
            mesh.triangles().len(),
            mesh.faces.len(),
            "{}: every face gives a triangle",
            body.name
        );
        tris += mesh.faces.len();
        for f in &mesh.faces {
            normal += 1;
            let n = f.normal();
            if (n.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() <= 0.05 {
                normal_ok += 1;
            }
        }
        for fv in &mesh.face_vertices {
            uv_total += 1;
            if fv.uv[0] == fv.uv[2] && fv.uv[1] == fv.uv[3] {
                uv_pairs += 1;
            }
        }
        let (mn, mx) = mesh.bounds_f32();
        let bx = [
            mesh.bounds[1] as f32 / FIXED_ONE as f32,
            mesh.bounds[3] as f32 / FIXED_ONE as f32,
            mesh.bounds[5] as f32 / FIXED_ONE as f32,
        ];
        if (bx[0] - mx[0]).abs() <= 0.002 && (bx[2] - mx[2]).abs() <= 0.002 {
            box_matches += 1;
        }
        let _ = mn;
    }
    assert_eq!(vmin, 250);
    assert_eq!(vmax, 322);
    assert_eq!(fmin, 925);
    assert_eq!(fmax, 1183);
    assert_eq!(tris, 51_350, "faces no total");
    assert_eq!(normal_ok, normal, "all normals are unit length");
    assert_eq!(normal, 51_350);
    assert_eq!(uv_total, 161_888);
    assert_eq!(uv_pairs, 161_876, "the 2nd UV pair repeats the 1st");
    assert_eq!(
        box_matches, 49,
        "the box of the file matches that of the vertices"
    );

    let rec = parse_body(&b, bodies[0].name_offset, bodies[0].data_end).unwrap();
    let (_, mesh) = parse_car_body(&b, &rec).unwrap();
    let (mn, mx) = mesh.bounds_f32();
    assert!(
        mn[0] < -0.033 && mx[0] > 0.033,
        "width > wheel track"
    );
    assert!(
        mn[2] < -0.051 && mx[2] > 0.051,
        "length > wheelbase"
    );
    let parts = find_wheel_parts(&b, bodies[0].data_offset, bodies[0].data_end);
    assert_eq!(parts.len(), 4);
    let lat = parts.iter().map(|p| p.lateral()).max().unwrap() as f32 / FIXED_ONE as f32;
    let lon = parts.iter().map(|p| p.longitudinal()).max().unwrap() as f32 / FIXED_ONE as f32;
    assert!(
        lat > 0.0 && lat < mx[0],
        "box width > wheel track"
    );
    assert!(lon < mx[2], "box length > wheelbase");
    eprintln!(
        "NOTE: 49/49 meshes · vertices {vmin}..{vmax} · faces {fmin}..{fmax} ({tris} in total) · unit normals {normal_ok}/{normal} · [u,v,u,v] {uv_pairs}/{uv_total} · file box = vertex box in {box_matches}/49"
    );
}

#[test]
fn the_face_index_points_to_the_lmcar_material() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let cars: Vec<_> = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::LmCar)
        .collect();
    let bodies: Vec<_> = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::Body)
        .collect();
    assert_eq!(cars.len(), 49);
    assert_eq!(bodies.len(), 49);

    let mut equal = 0usize;
    let mut textures_in_0_98 = 0usize;
    let mut records = 0usize;
    let mut distinct = std::collections::BTreeMap::new();
    for body in &bodies {
        let rec = parse_body(&b, body.name_offset, body.data_end).unwrap();
        let (_, mesh) = parse_car_body(&b, &rec).unwrap();
        let used: std::collections::BTreeSet<i32> =
            mesh.faces.iter().map(|f| f.index()).collect();
        let car = cars
            .iter()
            .filter(|s| s.data_end <= body.name_offset)
            .max_by_key(|s| s.data_end)
            .expect("there is an LMCARnn before the BODY");
        let l = lm24_data::lmcars::parse_lmcar(&b, car).expect("LMCARnn");
        if used
            .iter()
            .all(|&i| i >= 0 && (i as usize) < l.records.len())
        {
            equal += 1;
        }
        for r in &l.records {
            records += 1;
            let tex = u16::from_le_bytes([r.raw[0x08], r.raw[0x09]]);
            *distinct.entry(tex).or_insert(0usize) += 1;
        }
        assert!(
            l.records
                .iter()
                .all(|r| u16::from_le_bytes([r.raw[0x08], r.raw[0x09]]) < 99),
            "{}: the `u16` at +0x04 is a texture index (0..98)",
            body.name
        );
        if l.records
            .iter()
            .all(|r| u16::from_le_bytes([r.raw[0x08], r.raw[0x09]]) < 99)
        {
            textures_in_0_98 += 1;
        }
    }
    assert_eq!(
        equal, 49,
        "49/49: all face indices fall inside the table of `m + 1`"
    );
    assert_eq!(textures_in_0_98, 49);
    assert_eq!(
        records, 3_356,
        "material records in the 49 cars (3,307 + record 0 of each)"
    );
    assert_eq!(distinct.len(), 50, "distinct values of the `u16` at +0x04");
    assert_eq!(*distinct.keys().min().unwrap(), 0);
    assert_eq!(
        *distinct.keys().max().unwrap(),
        98,
        "99 `CarGroupNN` textures"
    );
    eprintln!(
        "NOTE: 49/49 cars with the face indices inside the table of `m + 1`; the 3,356 records use {} values of the `u16` at +0x08 (0..98 = the 99 textures of `lmcars.tex`).",
        distinct.len()
    );
}

#[test]
fn the_mesh_does_not_start_at_the_payload() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let first = secs
        .iter()
        .find(|s| s.kind == CarSectionKind::Body)
        .expect("there is a BODY");
    let rec = parse_body(&b, first.name_offset, first.data_end).unwrap();
    let (from, to) = car_payload_range(&b, &rec);
    let w = walk_mesh_layout(&b, from, true, to).expect("does not fail half way");
    assert_eq!(w.count('n'), Some(0), "at the start of the payload the count is 0");
    assert_ne!(w.end, to);
    assert_eq!(BODY_MESH_PREFIX, 0x30 + 3 * 2);
}

#[test]
fn the_triangle_color_indices_are_the_face_vertex_ones() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let bodies: Vec<_> = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::Body)
        .collect();
    let (mut faces, mut corners, mut different_three) = (0usize, 0usize, 0usize);
    for body in &bodies {
        let rec = parse_body(&b, body.name_offset, body.data_end).unwrap();
        let (_tr, mesh) = parse_car_body(&b, &rec).expect("the body mesh closes");
        assert_eq!(mesh.triangles().len(), mesh.faces.len());
        for (f, t) in mesh.faces.iter().zip(mesh.triangles()) {
            assert!(f.first >= 0, "{}: face without vertices", body.name);
            for k in 0..3 {
                let fv = mesh.face_vertices[f.first as usize + k];
                assert_eq!(
                    t.color_indices[k],
                    fv.color_index(),
                    "{} face {k}",
                    body.name
                );
                assert_eq!(t.colors[k], mesh.color(fv.color_index()));
                corners += 1;
            }
            faces += 1;
            if t.color_indices[1] != t.color_indices[0] || t.color_indices[2] != t.color_indices[0]
            {
                different_three += 1;
            }
        }
    }
    assert_eq!(bodies.len(), 49, "the 49 bodies");
    assert_eq!(faces, 51_350, "faces in the 49 cars");
    eprintln!(
        "NOTE: {faces} faces / {corners} corners; {different_three} faces with 3 different colour indices (the others have the same one in the 3 corners)."
    );
}
