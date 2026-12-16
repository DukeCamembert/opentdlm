//! Tests of the `.trk` cell (the 12-byte tail, the triangle fields and the 4 lists) against the
//! real files. They assert structure, counts and distributions, never content; without the
//! installation they pass with a note.
//!
//! The tail closes at 12 bytes in all 7,742 cells of the 14 `.trk`, and it is not 3 `i32` truncated
//! to `i16`.

use std::path::PathBuf;

use lm24_data::trk::TrkFile;
use lm24_data::trk_cell::{
    tails, list_identity_vs_faces, field_summary, tail_summary, list_summary, LEN_TAIL,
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

fn name(p: &PathBuf) -> String {
    p.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("?")
        .to_string()
}

#[test]
fn tail_closes_in_12_in_7742_cells() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total = 0usize;
    let mut without_closing = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let r = tail_summary(&t);
        assert_eq!(
            r.without_closing, 0,
            "{}: {} cells outside the closing of {LEN_TAIL}",
            p.display(),
            r.without_closing
        );
        assert_eq!(
            r.closings.get(&LEN_TAIL).copied().unwrap_or(0),
            r.cells,
            "{}: deviations seen {:?}",
            p.display(),
            r.closings
        );
        eprintln!("NOTE {}: {} cells with a mesh, closing {LEN_TAIL}", name(p), r.cells);
        total += r.cells;
        without_closing += r.without_closing;
    }
    assert_eq!(total, 7742, "the total of cells with a mesh in the 14 `.trk`");
    assert_eq!(without_closing, 0);
    eprintln!("NOTE: {total} cells, all closing at {LEN_TAIL} bytes.");
}

#[test]
fn three_i32_truncated_hypothesis_this_refuted() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let (mut cells, mut ok, mut gap, mut m8, mut f1_filling) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let r = tail_summary(&t);
        cells += r.cells;
        ok += r.hypothesis_3_i32;
        gap += r.hypothesis_3_i32_gap;
        m8 += r.f1_multiple_8;
        f1_filling += tails(&t).iter().filter(|(_, _, c)| c.f1() == 0 || c.f1() == -1).count();
    }
    assert_eq!(cells, 7742);
    assert_eq!(ok + gap, cells, "the two counts must add up to the total");
    assert_eq!(
        ok, f1_filling,
        "the hypothesis can only hold when `f1` is filler (0 or -1)"
    );
    assert_eq!(m8, cells, "`f1` is a multiple of 8 in ALL cells");
    assert!(
        ok * 100 < cells,
        "the hypothesis cannot hold in even 1 % of the cells: it holds in {ok}/{cells}"
    );
    eprintln!(
        "NOTE: hypothesis of 3 i32 truncated to i16 — holds in {ok}/{cells} ({:.2} %) and fails in {gap}; `f1` multiple of 8 in {m8}/{cells}.",
        100.0 * ok as f64 / cells as f64
    );
}

#[test]
fn tail_distribution_this_fixed() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let (mut cells, mut r6, mut r10) = (0usize, 0usize, 0usize);
    let mut flags: std::collections::BTreeMap<i16, usize> = Default::default();
    let mut serial: std::collections::BTreeMap<i32, usize> = Default::default();
    let (mut f0_min, mut f0_max, mut f1_min, mut f1_max) = (i16::MAX, i16::MIN, i16::MAX, i16::MIN);
    let (mut f0s, mut f1s) = (
        std::collections::BTreeSet::new(),
        std::collections::BTreeSet::new(),
    );
    let mut flag1_per_track: Vec<(String, usize, usize)> = Vec::new();
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let r = tail_summary(&t);
        cells += r.cells;
        r6 += r.reserved_6_zero;
        r10 += r.reserved_10_zero;
        for (k, v) in &r.flags {
            *flags.entry(*k).or_default() += v;
        }
        for (k, v) in &r.serial_minus_index {
            *serial.entry(*k).or_default() += v;
        }
        f0_min = f0_min.min(r.f0_min);
        f0_max = f0_max.max(r.f0_max);
        f1_min = f1_min.min(r.f1_min);
        f1_max = f1_max.max(r.f1_max);
        for (_, _, c) in tails(&t) {
            f0s.insert(c.f0());
            f1s.insert(c.f1());
        }
        flag1_per_track.push((
            name(p),
            r.flags.get(&1).copied().unwrap_or(0),
            r.cells,
        ));
    }
    assert_eq!(cells, 7742);
    assert_eq!(r6, cells, "`+6` is 0 in all cells");
    assert_eq!(r10, cells, "`+10` is 0 in all cells");
    assert_eq!(flags.get(&0).copied().unwrap_or(0), 7170);
    assert_eq!(flags.get(&1).copied().unwrap_or(0), 572, "the flag is only 0 or 1");
    assert_eq!(flags.len(), 2, "the flag `+8` only takes two values: {flags:?}");
    assert_eq!(serial.get(&2).copied().unwrap_or(0), 7170);
    assert_eq!(serial.get(&3).copied().unwrap_or(0), 572);
    assert_eq!(serial.len(), 2, "serial − index only takes 2 and 3: {serial:?}");
    assert_eq!(f0_min, 7);
    assert_eq!(f0_max, 8191);
    assert_eq!(f0s.len(), 160, "distinct values of `f0`");
    assert_eq!(f1_min, -16416);
    assert_eq!(f1_max, 32760);
    assert_eq!(f1s.len(), 199, "distinct values of `f1`");
    for (n, with_flag, n_cel) in &flag1_per_track {
        if n == "track07" {
            assert_eq!(with_flag, n_cel, "track07 has the flag in all cells");
            assert!(*with_flag > 0);
        } else {
            assert_eq!(*with_flag, 0, "{n} cannot have the flag = 1");
        }
    }
    eprintln!(
        "NOTE: tail — f0 7..8191 ({}) distinct, f1 {f1_min}..{f1_max} ({}) distinct, reserved at 0 in {r6}/{r10}, flags {flags:?}, serial−index {serial:?}.",
        f0s.len(),
        f1s.len()
    );
    eprintln!("NOTE: flag = 1 per track: {flag1_per_track:?}");
}

#[test]
fn triangle_fields_has_distribution_measure() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut faces = 0usize;
    let mut reserved: std::collections::BTreeMap<u8, usize> = Default::default();
    let mut f0e: std::collections::BTreeSet<u8> = Default::default();
    let mut f0f: std::collections::BTreeMap<u8, usize> = Default::default();
    let mut flags: std::collections::BTreeMap<u8, usize> = Default::default();
    let (mut b30, mut u16_18, mut race) = (0usize, 0usize, 0usize);
    let mut race_hi = 0usize;
    let (mut v14_min, mut v14_max) = (i32::MAX, i32::MIN);
    let (mut v18_min, mut v18_max) = (i32::MAX, i32::MIN);
    let mut vertical = 0usize;
    let mut horizontal_low = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let r = field_summary(&t);
        faces += r.faces;
        for (k, v) in &r.reserved_0c {
            *reserved.entry(*k).or_default() += v;
        }
        for k in r.field_0e.keys() {
            f0e.insert(*k);
        }
        for (k, v) in &r.field_0f {
            *f0f.entry(*k).or_default() += v;
        }
        for (k, v) in &r.flags_0d {
            *flags.entry(*k).or_default() += v;
        }
        b30 += r.field_14_30_bits;
        u16_18 += r.field_18_u16;
        race += r.field_18_lo8_race;
        race_hi += r.field_18_hi8_race;
        v14_min = v14_min.min(r.field_14_min);
        v14_max = v14_max.max(r.field_14_max);
        v18_min = v18_min.min(r.field_18_min);
        v18_max = v18_max.max(r.field_18_max);
        verticalis(&t, &mut vertical, &mut horizontal_low);
    }
    assert_eq!(faces, 325_782, "the faces of the 14 `.trk`");
    assert_eq!(reserved.len(), 1, "`+0x0C` only takes one value");
    assert_eq!(reserved.get(&0), Some(&faces), "`+0x0C` is 0 in ALL");
    assert_eq!(f0e.len(), 256, "`+0x0E` takes the 256 values of the byte");
    assert_eq!(f0f.len(), 3, "`+0x0F` only takes 3 values: {f0f:?}");
    assert_eq!(f0f.get(&0), Some(&209_154));
    assert_eq!(f0f.get(&1), Some(&111_568));
    assert_eq!(f0f.get(&2), Some(&5_060));
    assert_eq!(b30, faces, "`+0x14` uses only 30 bits in all faces");
    assert!(v14_max <= 0x3FFF_FFFF);
    assert_eq!(u16_18, faces, "`+0x18` is a `u16` in all faces");
    assert_eq!(v18_min, 257);
    assert_eq!(v18_max, 65_535);
    assert_eq!(race, faces, "the low byte of `+0x18` is a run of 1s in ALL");
    assert_eq!(
        race_hi, faces,
        "the high byte of `+0x18` is also a run of 1s in ALL"
    );
    assert_eq!(flags.len(), 22, "the 22 material flags measured");
    assert_eq!(flags.get(&8), Some(&82_420));
    assert_eq!(flags.get(&7), Some(&50_452));
    assert_eq!(flags.get(&6), Some(&48_916));
    assert_eq!(flags.get(&40), Some(&42_858));
    assert_eq!(flags.get(&38), Some(&24_566));
    assert_eq!(flags.get(&39), Some(&13_447));
    eprintln!(
        "NOTE: {faces} faces — +0x0C {reserved:?}; +0x0D {} values (22); +0x0E {} values; +0x0F {f0f:?}; +0x14 {v14_min}..{v14_max} (30 bits in {b30}); +0x18 {v18_min}..{v18_max} (u16 in {u16_18}); run of 1s in the low byte {race}, in the high byte {race_hi}.",
        flags.len(),
        f0e.len()
    );
    eprintln!("NOTE: vertical faces (n.y = 0): {vertical}; facing down (n.y < 0): {horizontal_low}");
}

fn verticalis(trk: &TrkFile, vertical: &mut usize, to_low: &mut usize) {
    for mesh in trk.cell_meshes() {
        for f in &mesh.faces {
            if f.plane[1] == 0 {
                *vertical += 1;
            } else if f.plane[1] < 0 {
                *to_low += 1;
            }
        }
    }
}

#[test]
fn four_lists_has_74965_inputs() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let (mut inputs, mut cells) = (0usize, 0usize);
    let mut by_list = [0usize; 4];
    let (mut gmin, mut gmax) = (u16::MAX, u16::MIN);
    let mut by_track: Vec<(String, usize, u16, u16, [usize; 4])> = Vec::new();
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let r = list_summary(&t);
        inputs += r.inputs;
        cells += r.cells_with_list;
        for (k, v) in r.by_list.iter().enumerate() {
            by_list[k] += v;
        }
        gmin = gmin.min(r.gama_min);
        gmax = gmax.max(r.gama_max);
        by_track.push((name(p), r.inputs, r.gama_min, r.gama_max, r.by_list));
    }
    assert_eq!(inputs, 74_965, "the entries of the 4 lists in the 14 `.trk`");
    assert_eq!(
        by_list.iter().sum::<usize>(),
        inputs,
        "the 4 lists must add up to the total"
    );
    assert!(by_track.iter().all(|(_, e, _, _, _)| *e > 0));
    eprintln!("NOTE: {inputs} entries in {cells} cells; per list {by_list:?}; range {gmin}..{gmax}");
    for (n, e, lo, hi, c) in &by_track {
        eprintln!("NOTE {n}: {e} entries, range {lo}..{hi}, (c1..c4) {c:?}");
    }
}

#[test]
fn list_identity_is_only_random() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut tot = lm24_data::trk_cell::Identity::default();
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        let i = list_identity_vs_faces(&t);
        tot.pairs += i.pairs;
        tot.first_inside += i.first_inside;
        tot.identity += i.identity;
        tot.pair_control += i.pair_control;
        tot.identity_control += i.identity_control;
        tot.second_fits += i.second_fits;
    }
    assert_eq!(tot.pairs, 74_965);
    assert_eq!(tot.first_inside, 69_616);
    assert_eq!(tot.identity, 623);
    assert_eq!(tot.pair_control, 67_874);
    assert_eq!(tot.identity_control, 618);
    assert_eq!(tot.second_fits, 69_153);
    assert!(
        tot.rate() < 0.05,
        "the identity gives {:.1} % — if the pair were (face, material) it would have to give ~100 %",
        100.0 * tot.rate()
    );
    assert!(
        (tot.rate() - tot.control_rate()).abs() < 0.01,
        "the identity ({:.2} %) and the control ({:.2} %) must be indistinguishable",
        100.0 * tot.rate(),
        100.0 * tot.control_rate()
    );
    eprintln!(
        "NOTE: the 1st value of the pair falls inside the cell's face count in {}/{} ({:.1} %) and the 2nd fits the number of materials in {}/{} ({:.1} %), but the IDENTITY (2nd == material of face[1st]) is {}/{} ({:.2} %) and the CONTROL (1st shifted by +1) {}/{} ({:.2} %): indistinguishable (just the ranges overlapping by chance).",
        tot.first_inside,
        tot.pairs,
        100.0 * tot.first_rate_inside(),
        tot.second_fits,
        tot.first_inside,
        100.0 * tot.second_fits as f64 / tot.first_inside.max(1) as f64,
        tot.identity,
        tot.first_inside,
        100.0 * tot.rate(),
        tot.identity_control,
        tot.pair_control,
        100.0 * tot.control_rate()
    );
}
