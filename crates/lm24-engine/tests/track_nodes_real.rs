
//! Track nodes in engine units, the alignment to the road and the regions, against the installed
//! `track02` (read only).

use std::path::PathBuf;

use lm24_data::trk::TrkFile;
use lm24_data::trk_nodes::Table;
use lm24_engine::ai::NODE_WITHOUT_LIMIT;
use lm24_engine::track::{game_alignment, align_road, NodeTrack, RAW_PER_U, U_PER_E};
use lm24_engine::world::World;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

/// The `track02` table, the world and the track aligned to the road (translation ICP).
fn track() -> Option<(Table, NodeTrack)> {
    let root = game_root()?;
    let t = TrkFile::open(root.join(r"Data\track02\track02.trk")).ok()?;
    let tab = Table::from_trk(&t).ok()?;
    let world = World::from_install(&root, 2).ok()?;
    let start = world.start?.point;
    let _ = start;
    let al = game_alignment(&tab, &world.track)?;
    let track = NodeTrack::from_table(&tab, al);
    Some((tab, track))
}

#[test]
fn track02_nodes_and_translation() {
    let Some((_, p)) = track() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(p.len(), 341);
    let al = p.alignment;
    assert_eq!((al.translation, al.height), ([0.0, 0.0], 0.0));
    println!("nodes in the game frame: RMS {:.3} E, max {:.3} E", al.rms, al.maximum);
    assert!(al.rms < 0.3, "RMS of nodes to the road {:.2} E", al.rms);
    assert!(al.maximum < 1.0, "max of nodes to the road {:.2} E", al.maximum);
    let n0 = p.nodes[0].center;
    let n0_e = [
        n0[0] as f32 / (RAW_PER_U as f32 * U_PER_E),
        n0[1] as f32 / (RAW_PER_U as f32 * U_PER_E),
        n0[2] as f32 / (RAW_PER_U as f32 * U_PER_E),
    ];
    let d = ((n0_e[0] - (-71.42)).powi(2) + (n0_e[2] - (-0.77)).powi(2)).sqrt();
    assert!(d < 8.0, "node 0 is {d:.2} E from the start");
    assert_eq!(
        p.nodes[0].center[0],
        (n0_e[0] * (RAW_PER_U as f32 * U_PER_E)).round() as i32
    );
}

#[test]
fn angles_and_speeds() {
    let Some((_, p)) = track() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for (i, node) in p.nodes.iter().enumerate() {
        for line in 0..4 {
            let a = node.angle(line);
            assert!(
                (0..4096).contains(&a),
                "the angle of node {i} line {line} is {a} (Q12)"
            );
        }
    }
    let without_limit = p.nodes.iter().filter(|n| n.without_limit()).count();
    assert!(
        without_limit > 0 && without_limit < p.len(),
        "{without_limit}/{} nodes without limit (B4 varies)",
        p.len()
    );
    assert!(p.nodes.iter().any(|n| n.speed < NODE_WITHOUT_LIMIT));
}

#[test]
fn four_lines_comes_from_points_4_7() {
    let Some((tab, p)) = track() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for i in [0usize, 8, 100, 328] {
        let node = &tab.nodes[i];
        for k in 0..4 {
            let line = node.points[4 + k];
            let expected = p.alignment.to_world([
                line[0] as f32 / U_PER_E,
                line[1] as f32 / U_PER_E,
                line[2] as f32 / U_PER_E,
            ]);
            let expected_raw = (expected[0] * RAW_PER_U as f32 * U_PER_E).round() as i32;
            assert!(
                (p.nodes[i].lines[k][0] - expected_raw).abs() <= 1,
                "line {k} of node {i} is not point {} ({} vs {})",
                4 + k,
                p.nodes[i].lines[k][0],
                expected_raw
            );
        }
    }
    let mut some = false;
    for node in &p.nodes {
        for k in 0..4 {
            let dx = (node.lines[k][0] - node.center[0]) as f64 / (RAW_PER_U as f64 * U_PER_E as f64);
            let dz = (node.lines[k][2] - node.center[2]) as f64 / (RAW_PER_U as f64 * U_PER_E as f64);
            if (dx * dx + dz * dz).sqrt() > 0.1 {
                some = true;
            }
        }
    }
    assert!(some, "the lines cannot all be the centre");
}

#[test]
fn regions_and_conversion_world_u() {
    let Some((tab, p)) = track() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let n0 = tab.nodes[0].center();
    assert_eq!(p.point_u_region(n0), Some(0));
    assert!(p.regions[28].iter().any(|c| c.contain(n0)));
    let n328 = tab.nodes[328].center();
    assert_eq!(p.point_u_region(n328), Some(28));
    let n8 = tab.nodes[8].center();
    assert_eq!(p.point_u_region(n8), Some(1));
    let m = [36.34f32, -3.47, -12.89];
    let u = p.world_to_u(m);
    let g = p.alignment.to_world([
        u[0] as f32 / U_PER_E,
        u[1] as f32 / U_PER_E,
        u[2] as f32 / U_PER_E,
    ]);
    for k in 0..3 {
        assert!((g[k] - m[k]).abs() < 1e-2, "axis {k}: {} vs {}", g[k], m[k]);
    }
    assert_eq!(p.nearest_node(p.nodes[100].center), 100);
}

#[test]
fn icp_already_only_finds_one_small_rest() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let (Ok(t), Ok(world)) = (
        TrkFile::open(root.join(r"Data\track02\track02.trk")),
        World::from_install(&root, 2),
    ) else {
        return;
    };
    let (Ok(tab), Some(start)) = (Table::from_trk(&t), world.start) else {
        return;
    };
    let al = align_road(&tab, &world.track, start.point).expect("ICP");
    let d = (al.translation[0].powi(2) + al.translation[1].powi(2)).sqrt();
    assert!(d < 2.5, "the ICP found {:?} E", al.translation);
}
