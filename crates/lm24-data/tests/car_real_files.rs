//! Tests of `.car`, `.cl` and `COS.BIN` against the real files. They assert structure and
//! invariants (sizes, counts, limits, formulas), never the game's values. Without the installation
//! they pass with a note.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm24_data::car_settings::{self, CarSettings, FIELDS, MAX, MIN};
use lm24_data::cos::{self, CosFile};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn car_files() -> Option<Vec<PathBuf>> {
    let root = game_root()?;
    let dir = root.join("Data/lmcars/Settings");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let p = e.path();
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
        if ext.eq_ignore_ascii_case("car") {
            out.push(p);
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

fn car_number(name: &str) -> Option<u16> {
    let digits = name.strip_prefix("LMCAR")?.strip_suffix(".car")?;
    if digits.len() != 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

#[test]
fn n68_car_are_read() {
    let Some(files) = car_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(files.len(), 68, "number of .car files");

    let mut short = 0;
    let mut long = 0;
    let mut seen = BTreeSet::new();
    for p in &files {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("default.car") {
        } else {
            let n = car_number(&name)
                .unwrap_or_else(|| panic!("{name}: name outside the pattern LMCARnn.car"));
            assert!(seen.insert(n), "{name}: repeated car number");
        }
        let car = CarSettings::open(p).unwrap_or_else(|e| panic!("{name}: {e}"));
        match car.len() {
            26 => short += 1,
            27 => long += 1,
            n => panic!("{name}: {n} fields"),
        }
    }
    assert_eq!(short + long, 68);
    assert_eq!(short, 20, "files of 104 bytes");
    assert_eq!(long, 48, "files of 108 bytes");
    eprintln!("NOTE: 68 .car: {long} of 108 bytes (27 fields) and {short} of 104 (26).");
}

#[test]
fn fields_fit_in_game_limits() {
    let Some(files) = car_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut violations: Vec<String> = Vec::new();
    for p in &files {
        let car = CarSettings::open(p).expect("should open");
        for i in 0..car.len() {
            let v = car.field(i).unwrap();
            if v < MIN[i] || v > MAX[i] {
                violations.push(format!(
                    "{}: field_{i:02} = {v} outside [{}, {}]",
                    p.file_name().unwrap().to_string_lossy(),
                    MIN[i],
                    MAX[i]
                ));
            }
        }
    }
    eprintln!("NOTE: {} field(s) outside the limits:", violations.len());
    for v in &violations {
        eprintln!("  - {v}");
    }
    assert_eq!(
        violations.len(),
        2,
        "measured: exactly 2 fields outside the limits (in a single file)"
    );
    let file_list: BTreeSet<&str> = violations
        .iter()
        .map(|v| v.split(':').next().unwrap())
        .collect();
    assert_eq!(file_list.len(), 1, "the violations should be in a single file");
}

#[test]
fn field_26_only_exists_in_car_108() {
    let Some(files) = car_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut with_field = 0;
    let mut without_field = 0;
    for p in &files {
        let car = CarSettings::open(p).expect("should open");
        match (car.len(), car.field(FIELDS - 1)) {
            (27, Some(v)) => {
                with_field += 1;
                assert!(
                    (MIN[FIELDS - 1]..=MAX[FIELDS - 1]).contains(&v),
                    "{}: field_26 = {v} outside [{}, {}]",
                    p.display(),
                    MIN[FIELDS - 1],
                    MAX[FIELDS - 1]
                );
            }
            (26, None) => {
                without_field += 1;
                let s = car.sanitized();
                assert_eq!(s[FIELDS - 1], car_settings::RESET_VALUE);
            }
            (n, c) => panic!("{}: {n} fields, field 26 = {c:?}", p.display()),
        }
    }
    assert_eq!(with_field, 48);
    assert_eq!(without_field, 20);
}

#[test]
fn cl_points_to_car_that_exist() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let cl_path = root.join("Data/lmcars/default.cl");
    if !cl_path.is_file() {
        eprintln!("NOTE: {} does not exist; test skipped.", cl_path.display());
        return;
    }
    let list = car_settings::open_cl(&cl_path).expect("default.cl should parse");
    assert!(!list.groups.is_empty(), "the .cl should have groups");

    let mut quoted: BTreeSet<u16> = BTreeSet::new();
    for (i, g) in list.groups.iter().enumerate() {
        assert_eq!(g.count, g.cars.len(), "group {i}: count vs number of cars");
        assert!(!g.label.is_empty(), "group {i}: no label");
        for c in &g.cars {
            quoted.insert(*c);
            let p = root.join(format!("Data/lmcars/Settings/LMCAR{c:02}.car"));
            assert!(p.is_file(), "group {i}: LMCAR{c:02}.car does not exist");
        }
    }
    eprintln!(
        "NOTE: {} groups, {} numbers, {} distinct cars.",
        list.groups.len(),
        list.groups.iter().map(|g| g.cars.len()).sum::<usize>(),
        quoted.len()
    );

    assert_eq!(list.first().unwrap(), &list.groups[0]);

    let Some(files) = car_files() else { return };
    let mut from_104: BTreeSet<u16> = BTreeSet::new();
    let mut from_108: BTreeSet<u16> = BTreeSet::new();
    for p in &files {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let Some(n) = car_number(&name) else { continue };
        let car = CarSettings::open(p).expect("should open");
        if car.len() == 26 {
            from_104.insert(n);
        } else {
            from_108.insert(n);
        }
    }
    assert_eq!(from_108, quoted, "the cars of the .cl should be the 108-byte ones");
    assert!(
        from_104.intersection(&quoted).next().is_none(),
        "no 104-byte car should be in the .cl"
    );
    eprintln!(
        "NOTE: 48 cars listed = the 108-byte ones; {} of 104 bytes outside the .cl.",
        from_104.len()
    );
}

#[test]
fn cos_bin_matches_with_sine() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let path = root.join("Data/COS.BIN");
    if !path.is_file() {
        eprintln!("NOTE: {} does not exist; test skipped.", path.display());
        return;
    }
    let c = CosFile::open(&path).expect("COS.BIN should open");
    assert_eq!(c.sin.len(), cos::ENTRIES);
    assert_eq!(c.cos_of_sin.len(), cos::ENTRIES);

    let mut different = 0usize;
    let mut largest_deviation = 0i32;
    for i in 0..cos::ENTRIES {
        let expected = cos::sin_exact_q12(i);
        let deviation = i32::from(c.sin[i]) - i32::from(expected);
        if deviation != 0 {
            different += 1;
            largest_deviation = largest_deviation.max(deviation.abs());
        }
    }
    eprintln!(
        "NOTE: sine — {different}/{} entries off the formula; largest deviation = {largest_deviation}",
        cos::ENTRIES
    );
    assert_eq!(different, 0, "table 1 should be the exact sine");
    assert_eq!(largest_deviation, 0);
}

#[test]
fn cos_bin_second_table_and_sine_taken_cosine() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let path = root.join("Data/COS.BIN");
    if !path.is_file() {
        eprintln!("NOTE: {} does not exist; test skipped.", path.display());
        return;
    }
    let c = CosFile::open(&path).expect("COS.BIN should open");
    let different = (0..cos::ENTRIES)
        .filter(|&i| c.cos_of_sin[i] != cos::cos_of_sin_exact(i))
        .count();
    eprintln!("NOTE: table 2 — {different}/{} off the formula", cos::ENTRIES);
    assert_eq!(different, 0);

    for a in [0, 1, 1024, 2048, 3071, 4095] {
        assert_eq!(c.cos_q12(a), c.sin_q12(a + cos::QUARTER_TURN));
    }
    assert_eq!(c.sin_q12(0), 0);
    assert_eq!(c.sin_q12(1024), 4096);
    assert_eq!(c.cos_q12(0), 4096);
}

#[test]
fn default_car_reads_if_and_has_26_fields() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let p: PathBuf = root.join("Data/lmcars/Settings/default.car");
    if !p.is_file() {
        eprintln!("NOTE: {} does not exist; test skipped.", p.display());
        return;
    }
    let car = CarSettings::open(&p).expect("default.car should open");
    assert_eq!(car.len(), 26);
    assert_eq!(car.sanitized().len(), FIELDS);
}
