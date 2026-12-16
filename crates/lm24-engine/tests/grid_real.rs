//! The computed grid ([`lm24_engine::grid`]) against the real files. Skipped without a game
//! installation.
//!
//! 1. On `track02` (Practice, 1 car) the slot matches the original's car (`+0x18 = −18 721 616`,
//!   `+0x20 = −202 668` raw, node `+0x540 = 340`) within its noise (0–127 raw in `x` and `z`).
//! 2. On every installed track the slot is near the road (less than half a lane from the node
//!   centre) and faces the next node.

use lm24_data::trk::TrkFile;
use lm24_data::trk_nodes::Table;
use lm24_engine::grid::{place_in_grid, GridSpacing};

fn tables() -> Option<Vec<(String, Table)>> {
    let root = lm24_core::game_dir::root();
    if !lm24_core::game_dir::exists(&root) {
        return None;
    }
    let out: Vec<(String, Table)> = lm24_core::game_dir::tracks(&root)
        .into_iter()
        .filter_map(|t| {
            let trk = TrkFile::open(&t.trk).ok()?;
            Some((t.dir_name, Table::from_trk(&trk).ok()?))
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

#[test]
fn track02_matches_with_measured_car_in_game() {
    let Some(tables) = tables() else {
        println!("[skip] no game installation");
        return;
    };
    let Some((_, t)) = tables.iter().find(|(n, _)| n.eq_ignore_ascii_case("track02")) else {
        println!("[skip] no track02");
        return;
    };
    let l = place_in_grid(t, 1, 0, GridSpacing::PRACTICE).unwrap();
    println!("track02: node {} rest {} pos_raw {:?} angle {}", l.node, l.rest, l.pos_raw, l.angle);
    assert_eq!(l.node, 340);
    assert_eq!(l.rest, 3700);
    let dx = -18_721_616 - l.pos_raw[0];
    let dz = -202_668 - l.pos_raw[2];
    assert!((0..128).contains(&dx), "dx = {dx} raw");
    assert!((0..128).contains(&dz), "dz = {dz} raw");
}

#[test]
fn in_all_tracks_place_stays_in_road_and_turned_to_front() {
    let Some(tables) = tables() else {
        println!("[skip] no game installation");
        return;
    };
    for (name, t) in &tables {
        let l = place_in_grid(t, 1, 0, GridSpacing::PRACTICE).unwrap();
        let node = &t.nodes[l.node];
        let c = node.center();
        let p = l.pos_u();
        let half = (((node.points[0][0] - c[0]) as f64).powi(2)
            + ((node.points[0][2] - c[2]) as f64).powi(2))
        .sqrt();
        let side = ((p[0] - c[0] as f64).powi(2) + (p[2] - c[2] as f64).powi(2)).sqrt();
        let s = t.nodes[(l.node + 1) % t.nodes.len()].center();
        let (dx, dz) = ((s[0] - c[0]) as f64, (s[2] - c[2]) as f64);
        let f = l.front();
        let cos = (f[0] as f64 * dx + f[1] as f64 * dz) / (dx * dx + dz * dz).sqrt();
        println!(
            "{name}: {} nodes | node {} rest {} | {:.0} u from the centre (half lane {:.0}) | front.heading = {cos:.3}",
            t.nodes.len(),
            l.node,
            l.rest,
            side,
            half
        );
        assert!(side < half + node.tail_i32[1] as f64, "{name}: {side:.0} u from the centre");
        assert!(cos > 0.9, "{name}: the node heading does not point to the next one ({cos:.3})");
    }
}
