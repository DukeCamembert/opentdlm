//! Tests of the 4 lists of the `.trk` cell against the 14 real files. They assert counts, relations
//! and offsets, never content; without the installation they pass with a note.
//!
//! The lists (74,965 entries, pairs of `u16`) are the mesh seams between neighbouring cells: the
//! 1st `u16` is a vertex of the cell itself and the 2nd its twin, at the same world position, in
//! the neighbour of that list. Each list holds exactly the twins of its neighbour.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm24_data::trk::TrkFile;
use lm24_data::trk_cell::meshes_per_index;

const SEAM: [(i64, i64); 4] = [(0, -1), (-1, -1), (1, -1), (-1, 0)];

const LIST_NAME: [&str; 4] = ["c1", "c2", "c3", "c4"];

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

#[derive(Default, Clone)]
struct Measure {
    inputs: [usize; 4],
    lists: usize,
    cells_with_mesh: usize,
    gama_min: u16,
    gama_max: u16,
    first_inside_nv: [usize; 4],
    strict_ascending: usize,
    repeated_a: usize,
    repeated_b: usize,
    repeated_pair: usize,
    offsets: Vec<(usize, usize, usize)>,
    complete: [(usize, usize, usize, usize, usize); 4],
}

impl Measure {
    fn new() -> Self {
        Self {
            gama_min: u16::MAX,
            offsets: vec![(0, 0, 0); 4 * 25],
            ..Default::default()
        }
    }

    fn pairing(&self, k: usize, dr: i64, dc: i64) -> (usize, usize, usize) {
        self.offsets[k * 25 + (dr + 2) as usize * 5 + (dc + 2) as usize]
    }
}

fn measure(trk: &TrkFile) -> Measure {
    let (n, m) = trk.dims;
    let meshes = meshes_per_index(trk);
    let mut r = Measure::new();
    r.cells_with_mesh = meshes.len();

    for cell in &trk.cells {
        let Some(mesh) = meshes.get(&cell.index) else {
            continue;
        };
        let nv = mesh.vertices.len();
        let row = (cell.index / m as usize) as i64;
        let col = (cell.index % m as usize) as i64;
        for (k, list) in cell.lists.iter().enumerate() {
            if list.is_empty() {
                continue;
            }
            r.lists += 1;
            r.inputs[k] += list.len();
            let mut seen_a: BTreeSet<u16> = BTreeSet::new();
            let mut seen_b: BTreeSet<u16> = BTreeSet::new();
            let mut seen_pair: BTreeSet<(u16, u16)> = BTreeSet::new();
            let (mut rep_a, mut rep_b, mut rep_pair) = (false, false, false);
            let mut ascending = true;
            let mut previous: Option<u16> = None;
            for &(a, b) in list {
                let (au, bu) = (a as usize, b as usize);
                r.gama_min = r.gama_min.min(a).min(b);
                r.gama_max = r.gama_max.max(a).max(b);
                if au < nv {
                    r.first_inside_nv[k] += 1;
                }
                if !seen_a.insert(a) {
                    rep_a = true;
                }
                if !seen_b.insert(b) {
                    rep_b = true;
                }
                if !seen_pair.insert((a, b)) {
                    rep_pair = true;
                }
                if let Some(p) = previous {
                    if a <= p {
                        ascending = false;
                    }
                }
                previous = Some(a);

                if au >= nv {
                    continue;
                }
                for dr in -2i64..=2 {
                    for dc in -2i64..=2 {
                        if dr == 0 && dc == 0 {
                            continue;
                        }
                        let (r2, c2) = (row + dr, col + dc);
                        if r2 < 0 || c2 < 0 || r2 >= n as i64 || c2 >= m as i64 {
                            continue;
                        }
                        let j = r2 as usize * m as usize + c2 as usize;
                        let Some(nb) = meshes.get(&j) else { continue };
                        if bu >= nb.vertices.len() {
                            continue;
                        }
                        let p = mesh.vertices[au];
                        let q = nb.vertices[bu];
                        let dx = (p[0] - q[0]) as i64;
                        let dy = (p[1] - q[1]) as i64;
                        let dz = (p[2] - q[2]) as i64;
                        let o = &mut r.offsets[k * 25 + (dr + 2) as usize * 5 + (dc + 2) as usize];
                        o.0 += 1;
                        if dy == 0 && dx == dr * 0x2000 && dz == dc * 0x2000 {
                            o.1 += 1;
                        } else if dy == 0 && dx == -dr * 0x2000 && dz == -dc * 0x2000 {
                            o.2 += 1;
                        }
                    }
                }
            }
            if ascending {
                r.strict_ascending += 1;
            }
            if rep_a {
                r.repeated_a += 1;
            }
            if rep_b {
                r.repeated_b += 1;
            }
            if rep_pair {
                r.repeated_pair += 1;
            }

            let (dr, dc) = SEAM[k];
            let (r2, c2) = (row + dr, col + dc);
            if r2 < 0 || c2 < 0 || r2 >= n as i64 || c2 >= m as i64 {
                continue;
            }
            let j = r2 as usize * m as usize + c2 as usize;
            let Some(nb) = meshes.get(&j) else { continue };
            let desloc = [dr as i32 * 0x2000, 0, dc as i32 * 0x2000];
            let mut twins = 0usize;
            for p in &mesh.vertices {
                let target = [p[0] - desloc[0], p[1] - desloc[1], p[2] - desloc[2]];
                if nb.vertices.contains(&target) {
                    twins += 1;
                }
            }
            let c = &mut r.complete[k];
            c.0 += 1;
            c.1 += list.len();
            c.2 += twins;
            if twins == list.len() {
                c.3 += 1;
            }
            if list.len() > twins {
                c.4 += 1;
            }
        }
    }
    r
}

fn accumulate(o: &mut Measure, m: &Measure) {
    for k in 0..4 {
        o.inputs[k] += m.inputs[k];
        o.first_inside_nv[k] += m.first_inside_nv[k];
        for i in 0..5 {
            match i {
                0 => o.complete[k].0 += m.complete[k].0,
                1 => o.complete[k].1 += m.complete[k].1,
                2 => o.complete[k].2 += m.complete[k].2,
                3 => o.complete[k].3 += m.complete[k].3,
                _ => o.complete[k].4 += m.complete[k].4,
            }
        }
    }
    for (i, v) in m.offsets.iter().enumerate() {
        o.offsets[i].0 += v.0;
        o.offsets[i].1 += v.1;
        o.offsets[i].2 += v.2;
    }
    o.lists += m.lists;
    o.cells_with_mesh += m.cells_with_mesh;
    o.gama_min = o.gama_min.min(m.gama_min);
    o.gama_max = o.gama_max.max(m.gama_max);
    o.strict_ascending += m.strict_ascending;
    o.repeated_a += m.repeated_a;
    o.repeated_b += m.repeated_b;
    o.repeated_pair += m.repeated_pair;
}

fn read_everything() -> Option<(Vec<(String, Measure)>, Measure)> {
    let files = track_trk_files()?;
    let mut by_file = Vec::new();
    let mut total = Measure::new();
    for p in &files {
        let t = TrkFile::open(p).expect("devia abrir o .trk");
        let m = measure(&t);
        accumulate(&mut total, &m);
        by_file.push((name(p), m));
    }
    Some((by_file, total))
}

#[test]
fn four_lists_has_inputs_measures() {
    let Some((by_file, total)) = read_everything() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(total.inputs, [30_063, 7_067, 7_841, 29_994]);
    assert_eq!(total.inputs.iter().sum::<usize>(), 74_965);
    assert_eq!(total.cells_with_mesh, 7_742);
    assert_eq!(total.lists, 17_043);
    let expected: [(&str, [usize; 4]); 14] = [
        ("track02", [2426, 314, 553, 2389]),
        ("track03", [2368, 881, 966, 2462]),
        ("track04", [1560, 148, 249, 1032]),
        ("track05", [2519, 618, 659, 2410]),
        ("track06", [1780, 433, 488, 2215]),
        ("track07", [2940, 569, 419, 2179]),
        ("track08", [1791, 537, 552, 2148]),
        ("track09", [1834, 393, 355, 1643]),
        ("track12", [2453, 324, 561, 2426]),
        ("track13", [2410, 864, 963, 2492]),
        ("track15", [2517, 620, 659, 2406]),
        ("track16", [1794, 431, 508, 2355]),
        ("track18", [1832, 544, 556, 2180]),
        ("track19", [1839, 391, 353, 1657]),
    ];
    assert_eq!(
        by_file.len(),
        expected.len(),
        "the 14 track `.trk`"
    );
    for ((n, m), (expected_name, inputs)) in by_file.iter().zip(expected.iter()) {
        assert_eq!(n.as_str(), *expected_name);
        assert_eq!(&m.inputs, inputs, "{n}: entries per list");
    }
    eprintln!(
        "NOTE: 74,965 entries {:?}; 7,742 cells with a mesh; 17,043 non-empty lists; range {}..{}.",
        total.inputs, total.gama_min, total.gama_max
    );
    for (n, m) in &by_file {
        eprintln!("NOTE {n}: {:?} entries", m.inputs);
    }
}

#[test]
fn each_list_seam_measured_neighbor() {
    let Some((by_file, total)) = read_everything() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for (n, m) in &by_file {
        for k in 0..4 {
            let (tested, pos, neg) = m.pairing(k, SEAM[k].0, SEAM[k].1);
            assert_eq!(
                tested, m.inputs[k],
                "{n}/{}: every entry should have a neighbour with a mesh",
                LIST_NAME[k]
            );
            assert_eq!(
                pos, m.inputs[k],
                "{n}/{}: the pair does not close in the neighbour (dr {}, dc {})",
                LIST_NAME[k], SEAM[k].0, SEAM[k].1
            );
            assert_eq!(
                neg, 0,
                "{n}/{}: the sign of the measured offset is always positive",
                LIST_NAME[k]
            );
        }
    }
    for k in 0..4 {
        let (tested, pos, neg) = total.pairing(k, SEAM[k].0, SEAM[k].1);
        assert_eq!(tested, total.inputs[k]);
        assert_eq!(pos, total.inputs[k], "{}: 100 % in the best offset", LIST_NAME[k]);
        assert_eq!(neg, 0);
        let mut best_other = 0.0f64;
        let mut which = (0i64, 0i64);
        for dr in -2i64..=2 {
            for dc in -2i64..=2 {
                if (dr, dc) == SEAM[k] || (dr == 0 && dc == 0) {
                    continue;
                }
                let (t, p, ng) = total.pairing(k, dr, dc);
                if t == 0 {
                    continue;
                }
                let rate = p.max(ng) as f64 / t as f64;
                if rate > best_other {
                    best_other = rate;
                    which = (dr, dc);
                }
            }
        }
        assert!(
            best_other < 0.5,
            "{}: the best offset that is NOT the winner gives {:.1} % — it must stay far from the winner's 100 % (dr {}, dc {})",
            LIST_NAME[k],
            100.0 * best_other,
            which.0,
            which.1
        );
        eprintln!(
            "NOTE: {} seam (dr {}, dc {}) in 100 % of {} entries; the best non-winner is (dr {}, dc {}) with {:.1} %.",
            LIST_NAME[k],
            SEAM[k].0,
            SEAM[k].1,
            total.inputs[k],
            which.0,
            which.1,
            100.0 * best_other
        );
    }
}

#[test]
fn list_is_complete_and_one_pairing() {
    let Some((by_file, total)) = read_everything() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(total.lists, 17_043);
    assert_eq!(
        total.strict_ascending, total.lists,
        "every list is strictly ascending in the 1st `u16`"
    );
    assert_eq!(total.repeated_a, 0, "no list repeats the 1st `u16`");
    assert_eq!(total.repeated_b, 0, "no list repeats the 2nd `u16`");
    assert_eq!(total.repeated_pair, 0, "no pair repeats in the same list");
    for k in 0..4 {
        assert_eq!(
            total.first_inside_nv[k], total.inputs[k],
            "{}: the 1st `u16` is always a vertex of the cell itself",
            LIST_NAME[k]
        );
        let (cells, inputs, twins, equal, largest) = total.complete[k];
        assert_eq!(cells, total.lists_per_list(k), "{}: cells measured", LIST_NAME[k]);
        assert_eq!(inputs, total.inputs[k]);
        assert_eq!(
            inputs, twins,
            "{}: the entries must be exactly the twins of the neighbour",
            LIST_NAME[k]
        );
        assert_eq!(equal, cells, "{}: all lists close pair by pair", LIST_NAME[k]);
        assert_eq!(largest, 0, "{}: no list is longer than the twins", LIST_NAME[k]);
        eprintln!(
            "NOTE: {} — {} cells, {} entries, {} twins (all equal).",
            LIST_NAME[k], cells, inputs, twins
        );
    }
    for (n, m) in &by_file {
        for k in 0..4 {
            assert_eq!(m.complete[k].1, m.inputs[k], "{n}/{}", LIST_NAME[k]);
            assert_eq!(m.complete[k].1, m.complete[k].2, "{n}/{}: twins", LIST_NAME[k]);
            assert_eq!(m.complete[k].4, 0, "{n}/{}: list longer than the twins", LIST_NAME[k]);
        }
    }
}

impl Measure {
    fn lists_per_list(&self, k: usize) -> usize {
        self.complete[k].0
    }
}
