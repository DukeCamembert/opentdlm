//! Tests of `lmcars.trk` (the car meshes) against the real file. Without the installation they pass
//! with a note.
//!
//! The criterion is the exact end: walking an `LMCARnn` section (`i32` + `m × 0x1C` + `n × 8`
//! normals + `i32`), the cursor lands exactly on the sentinel that closes it (`parse_lmcar` refuses
//! leftovers).

use std::path::PathBuf;

use lm24_data::lmcars::{
    find_car_section, parse_lmcar, probe_body, scan_car_sections, CarSectionKind, NORMAL_UNIT,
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
fn sections_are_49_lmcar_and_49_body() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    assert_eq!(b.len(), 5_499_631, "tamanho do lmcars.trk");

    let secs = scan_car_sections(&b);
    let lmcar = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::LmCar)
        .count();
    let body = secs
        .iter()
        .filter(|s| s.kind == CarSectionKind::Body)
        .count();
    assert_eq!(secs.len(), 98, "sections");
    assert_eq!(lmcar, 49, "LMCARnn");
    assert_eq!(body, 49, "BODY");

    for (i, s) in secs.iter().enumerate() {
        let expected = if i % 2 == 0 {
            CarSectionKind::LmCar
        } else {
            CarSectionKind::Body
        };
        assert_eq!(s.kind, expected, "section {i} ({})", s.name);
    }

    assert_eq!(secs[0].name, "LMCAR01");
    assert_eq!(secs[0].data_offset, 0x40);
    assert_eq!(secs[0].data_end, 0x3994);

    assert_eq!(lm24_data::trk::scan_sections(&b).len(), 50);
}

#[test]
fn every_lmcar_section_closes_exactly() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);

    let mut closed = 0usize;
    let mut total_records = 0usize;
    let mut total_normal = 0usize;
    for s in secs.iter().filter(|s| s.kind == CarSectionKind::LmCar) {
        let p = parse_lmcar(&b, s).unwrap_or_else(|e| panic!("{} should close: {e}", s.name));
        assert_eq!(p.cursor, s.data_end, "{} : cursor", s.name);
        assert_eq!(
            s.len(),
            8 + (p.records.len() - 1) * 0x1C + p.normals.len() * 8,
            "{} : size sum",
            s.name
        );
        assert_eq!(p.header, 0, "{} : header", s.name);
        assert_eq!(p.tail, 0, "{} : tail", s.name);
        assert!(p.records.len() >= 30, "{} : records", s.name);
        assert!(p.normals.len() >= 1000, "{} : normals", s.name);
        for i in 0..p.normals.len() {
            assert!(
                p.normal_is_unit(i),
                "{} : normal {i} is not unit length",
                s.name
            );
        }
        let (min, max) = p.normal_bounds().expect("there are normals");
        for k in 0..3 {
            assert!(
                min[k] >= -NORMAL_UNIT as i16 && max[k] <= NORMAL_UNIT as i16,
                "{} : box of the normals outside ±4096",
                s.name
            );
        }
        closed += 1;
        total_records += p.records.len();
        total_normal += p.normals.len();
    }
    assert_eq!(closed, 49, "LMCARnn sections that close");

    eprintln!(
        "NOTE: 49 LMCARnn close exactly; {total_records} records of 28 B, {total_normal} normals (all unit length); 0 left."
    );
}

#[test]
fn lmcar01_and_lmcar81_have_the_measured_counts() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);

    let s = find_car_section(&secs, "LMCAR01").expect("LMCAR01");
    let p = parse_lmcar(&b, s).expect("LMCAR01 should close");
    assert_eq!(s.len(), 14_676);
    assert_eq!(
        p.records.len(),
        66,
        "records of LMCAR01 (`0x42` at `data − 0x20`)"
    );
    assert_eq!(p.normals.len(), 1606, "normals of LMCAR01");
    assert_eq!(p.cursor, 0x3994);

    let s = find_car_section(&secs, "LMCAR81").expect("LMCAR81");
    let p = parse_lmcar(&b, s).expect("LMCAR81 should close");
    assert_eq!(s.len(), 14_300);
    assert_eq!(p.records.len(), 58);
    assert_eq!(p.normals.len(), 1587);
}

#[test]
fn body_does_not_close_with_the_attempted_layouts() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");
    let secs = scan_car_sections(&b);
    let first_body = secs
        .iter()
        .find(|s| s.kind == CarSectionKind::Body)
        .expect("there is a BODY");

    assert_eq!(first_body.name, "BODY");
    assert_eq!(first_body.data_offset, 0x39D9);
    assert_eq!(first_body.data_end, 0x1BDF8);
    assert_eq!(first_body.len(), 99_359, "size of the BODY of the 1st car");

    let p = probe_body(&b, first_body);
    assert!(!p.lmcar_layout_closes);

    assert_eq!(p.marker_ffff, 10, "0x0000FFFF markers in the BODY");

    assert!(
        p.uv_permille[3] > 850,
        "f32 in [0,1] at alignment 3: {} per thousand",
        p.uv_permille[3]
    );

    let run = p.longest_uv_run.expect("there should be a sequence");
    assert!(
        run.records >= 3000,
        "sequence of UV records: {}",
        run.records
    );

    eprintln!(
        "NOTE: BODY of the 1st car = {} bytes; f32 in [0,1] (alignment 3) = {} per thousand; longest UV sequence = {} records of 20 B.",
        first_body.len(),
        p.uv_permille[3],
        run.records
    );
}

#[test]
fn cars_are_not_built_from_track_cell_records() {
    let Some(path) = lmcars_trk() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let b = std::fs::read(&path).expect("read lmcars.trk");

    let occurrences = |pat: &[u8]| -> usize { b.windows(pat.len()).filter(|w| *w == pat).count() };
    assert_eq!(occurrences(b"ACK"), 0, "code 'ACK' (= .trk cell)");
    assert_eq!(occurrences(b"Z0-X"), 0, "name 'Z0-X?-T' (.trk cell)");
}

#[test]
fn the_body_and_wheel_poses_are_identity_and_wheels_fit_the_box() {
    use lm24_data::lmcars_body::{find_wheel_parts, parse_body, parse_car_body, FIXED_ONE};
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

    let mut bodies_id = 0usize;
    let mut wheels = 0usize;
    let mut wheels_id = 0usize;
    let mut inside = 0usize;
    for body in &bodies {
        let rec = parse_body(&b, body.name_offset, body.data_end).expect("BODY");
        let (tr, mesh) = parse_car_body(&b, &rec).expect("the body closes");
        if tr.is_identity() {
            bodies_id += 1;
        }
        let (mn, mx) = mesh.bounds_f32();
        for p in find_wheel_parts(&b, body.data_offset, body.data_end) {
            wheels += 1;
            if p.matrix_is_identity() {
                wheels_id += 1;
            }
            let [lat, _h, lon] = p.position();
            let (x, z) = (lat as f32 / FIXED_ONE as f32, lon as f32 / FIXED_ONE as f32);
            if (mn[0]..=mx[0]).contains(&x) && (mn[2]..=mx[2]).contains(&z) {
                inside += 1;
            }
        }
    }
    eprintln!("NOTE: {bodies_id}/{} identity bodies · {wheels_id}/{wheels} identity wheels · {inside}/{wheels} inside the box",
        bodies.len());
    assert_eq!(
        bodies_id,
        bodies.len(),
        "the transform of the body is the identity"
    );
    assert_eq!(wheels, 4 * bodies.len(), "4 wheels per car");
    assert_eq!(wheels_id, wheels, "the matrix of the wheel is the identity");
    assert_eq!(inside, wheels, "the position of the wheel falls inside the box (X,Z)");
}
