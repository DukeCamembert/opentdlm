//! Tests of the region and node tables (`trk_nodes`) against the real `.trk` files. Without the
//! installation they pass with a note.

use std::path::PathBuf;

use lm24_data::trk::TrkFile;
use lm24_data::trk_nodes::{b4_speed, Table, NODE_SIZE};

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

fn track02() -> Option<(TrkFile, Table)> {
    let root = game_root()?;
    let p = root.join(r"Data\track02\track02.trk");
    let t = TrkFile::open(&p).expect("track02.trk");
    let tab = Table::from_trk(&t).expect("the table of track02");
    Some((t, tab))
}

#[test]
fn track02_measure_counts() {
    let Some((t, tab)) = track02() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(tab.offset, 0x2B72C3, "the start of the tail of track02");
    assert_eq!(tab.offset, t.tail_start, "the table is the start of the tail");
    assert_eq!(tab.regions.len(), 33, "33 regions");
    assert_eq!(
        tab.regions.iter().map(|r| r.boxes.len()).sum::<usize>(),
        692,
        "692 boxes in total"
    );
    assert_eq!(tab.nodes.len(), 341, "341 nodes");
    assert!(tab.regions.iter().all(|r| r.extra == 0), "the 33 extras are 0");
    let b = t.bytes();
    let s = u32_le(b, tab.end);
    assert_eq!(s, 56, "56 sound samples right after the table");
    assert_eq!(
        tab.end + 4 + 20 * s as usize + 353,
        b.len(),
        "table + samples + the final 353 B close to the byte"
    );
    assert_eq!(tab.end - tab.offset, 57_149, "the table reads 57 149 B");
}

#[test]
fn track02_center_of_in_0() {
    let Some((_, tab)) = track02() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let n0 = &tab.nodes[0];
    assert_eq!(
        n0.points[0],
        [-290_355, 1303, -6537],
        "the 1st point of node 0"
    );
    assert_eq!(
        n0.points[1],
        [-288_225, 1303, -4505],
        "the 2nd point of node 0"
    );
    assert_eq!(n0.center(), [-289_290, 1303, -5521], "the average of the two");
    let d = {
        let (a, b) = (n0.center(), tab.nodes[340].center());
        (((a[0] - b[0]) as i64).pow(2) + ((a[2] - b[2]) as i64).pow(2)) as f64
    }
    .sqrt();
    assert!(d < 5_000.0, "node 340 closes the lap (distance {d:.0} u)");
}

#[test]
fn track02_speed_comes_from_b4() {
    let Some((_, tab)) = track02() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(b4_speed(200), 0xAB4A, "B4=200 means no limit");
    assert_eq!(tab.nodes[0].b4(), 200);
    let without_limit = tab.nodes.iter().filter(|n| n.speed() > 0xAB49).count();
    assert!(
        without_limit > 0 && without_limit < tab.nodes.len(),
        "B4 varies: {without_limit}/{} nodes without a limit",
        tab.nodes.len()
    );
    for n in &tab.nodes {
        assert!(
            (1..=0xAB4A).contains(&n.speed()),
            "the speed of a node must be positive and <= 0xAB4A (B4={})",
            n.b4()
        );
    }
    assert!(tab.nodes.iter().any(|n| n.speed() < 0x8000));
}

#[test]
fn n14_tracks_close() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(files.len(), 14, "the 14 installed `.trk` files");
    for p in files {
        let t = TrkFile::open(&p).expect("o .trk");
        let tab = Table::from_trk(&t).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert_eq!(tab.regions.len(), 33, "{}: 33 regions", p.display());
        let boxes: usize = tab.regions.iter().map(|r| r.boxes.len()).sum();
        assert!(
            (48..=692).contains(&boxes),
            "{}: {boxes} boxes (measured 48…692)",
            p.display()
        );
        assert!(
            (258..=562).contains(&tab.nodes.len()),
            "{}: {} nodes (measured 258…562)",
            p.display(),
            tab.nodes.len()
        );
        assert_eq!(
            tab.end - tab.offset - 1,
            4
                + 16 * tab.regions.len()
                + 8 * tab.regions.len()
                + tab
                    .regions
                    .iter()
                    .map(|r| 4 + 16 * r.boxes.len() + 4)
                    .sum::<usize>()
                + 4
                + NODE_SIZE * tab.nodes.len(),
            "{}: the size of the table matches the structure",
            p.display()
        );
        let b = t.bytes();
        let s = u32_le(b, tab.end);
        assert!((1..=200).contains(&s), "{}: S = {s} samples", p.display());
        assert_eq!(
            tab.end + 4 + 20 * s as usize + 353,
            b.len(),
            "{}: the table + samples + 353 B close to the byte",
            p.display()
        );
    }
}

fn u32_le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

#[test]
fn track02_pits_and_lane_measures_in_ce() {
    let Some((_, tab)) = track02() else {
        println!("[skip] no track02");
        return;
    };
    let pits: Vec<usize> = (0..=4).chain(335..=340).collect();
    assert_eq!(tab.pits(), pits);
    for (i, node) in tab.nodes.iter().enumerate() {
        let lane = (313..=340).contains(&i) || i <= 26;
        assert_eq!(node.from_pits_lane(), lane, "node {i}: +0x4d");
    }
    let b = tab.runtime_flags();
    for (i, v) in b.iter().enumerate() {
        let expected = if pits.contains(&i) {
            0x18
        } else if i <= 30 || i >= 309 {
            0x10
        } else {
            0
        };
        assert_eq!(*v, expected, "node {i}: runtime +0x4c");
    }
}

#[test]
fn length_44_base_52_and_1aa8() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(files.len(), 14);
    for f in files {
        let t = TrkFile::open(&f).expect("trk");
        let tab = Table::from_trk(&t).expect("table");
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        for (i, node) in tab.nodes.iter().enumerate() {
            let c = node.center();
            for v in 4..6 {
                for k in [0, 2] {
                    let d = node.points[v][k] as i64 - c[k] as i64;
                    assert!(
                        (i16::MIN as i64..=i16::MAX as i64).contains(&d),
                        "{name}: node {i}: lane offset {} ({k}) = {d}",
                        v - 4
                    );
                }
            }
            assert!(node.length_44() > 0, "{name}: node {i}: +0x44 = {}", node.length_44());
        }
        let nv = tab.in_from_lap();
        assert!(nv.windows(2).all(|w| w[0].base_52 <= w[1].base_52), "{name}: +0x52 goes down");
        let sum: i64 = tab.nodes.iter().map(|n| n.length_44() as i64).sum();
        assert_eq!(tab.length_1aa8() as i64, sum / 92 + 1, "{name}");
        let sample: Vec<(i32, i64)> = (0..3)
            .map(|i| {
                let (a, b) = (tab.nodes[i].lane_point(0), tab.nodes[i + 1].lane_point(0));
                let d = (((b[0] - a[0]) as f64).powi(2) + ((b[2] - a[2]) as f64).powi(2)).sqrt();
                (tab.nodes[i].length_44(), d.round() as i64)
            })
            .collect();
        println!(
            "{name}: {} nodes | 1aa8 {} | last +0x52 {} | (+0x44, distance of lane 0) of nodes 0..2: {sample:?}",
            tab.nodes.len(),
            tab.length_1aa8(),
            nv.last().unwrap().base_52
        );
    }
}

#[test]
fn byte_1aac_of_each_track() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for f in files {
        let t = TrkFile::open(&f).expect("trk");
        let tab = Table::from_trk(&t).expect("table");
        println!("1aac {} = {}", f.file_name().unwrap().to_string_lossy(), tab.byte_1aac);
    }
}
