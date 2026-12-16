//! AI tests against the installed game files, read at run time. Without a game installation they
//! are skipped.
//!
//! They check that the node list can be built from a `.trk`'s real geometry, and that a car placed
//! at each real node gets a coherent target from the sensor.

use std::path::PathBuf;

use lm24_data::ai_sense;
use lm24_data::car_sim::{CarState, Driver};
use lm24_data::trk::TrkFile;

use lm24_engine::ai::{
    nose, heading, sense_track, EnvironmentAi, StateAi, ConfigAi, No, NODE_WITHOUT_LIMIT,
};
use lm24_engine::world::Track;

fn root() -> Option<PathBuf> {
    let root = lm24_core::game_dir::root();
    lm24_core::game_dir::exists(&root).then_some(root)
}

fn skip() -> bool {
    if root().is_none() {
        eprintln!("[skip] no game installation");
        return true;
    }
    false
}

fn track(n: u32) -> Option<Track> {
    let root = root()?;
    let list = lm24_core::game_dir::tracks(&root);
    let t = list.iter().find(|t| t.number == n).or_else(|| list.first())?;
    let trk = TrkFile::open(&t.trk).ok()?;
    Some(Track::from_trk(&trk))
}

fn real_change(p: &Track, how_many: usize) -> Vec<No> {
    let (n, m) = p.dims;
    let center = |c: &lm24_engine::world::Cell| -> Option<[i32; 3]> {
        let (a, b) = c.box_in_world()?;
        Some([
            ((a[0] + b[0]) * 0.5 * 262_144.0) as i32,
            ((a[1] + b[1]) * 0.5 * 262_144.0) as i32,
            ((a[2] + b[2]) * 0.5 * 262_144.0) as i32,
        ])
    };
    let mut best: Vec<[i32; 3]> = Vec::new();
    let mut runs: Vec<Vec<[i32; 3]>> = Vec::new();
    for line in 0..n {
        let mut run: Vec<[i32; 3]> = Vec::new();
        for column in 0..m {
            match p.cell(line, column).and_then(|c| c.has_mesh().then(|| center(c)).flatten()) {
                Some(q) => run.push(q),
                None => {
                    if run.len() > 1 {
                        runs.push(std::mem::take(&mut run));
                    } else {
                        run.clear();
                    }
                }
            }
        }
        if run.len() > 1 {
            runs.push(run);
        }
    }
    for column in 0..m {
        let mut run: Vec<[i32; 3]> = Vec::new();
        for line in 0..n {
            match p.cell(line, column).and_then(|c| c.has_mesh().then(|| center(c)).flatten()) {
                Some(q) => run.push(q),
                None => {
                    if run.len() > 1 {
                        runs.push(std::mem::take(&mut run));
                    } else {
                        run.clear();
                    }
                }
            }
        }
        if run.len() > 1 {
            runs.push(run);
        }
    }
    for r in &runs {
        if r.len() > best.len() {
            best = r.clone();
        }
    }
    if best.len() < 8 {
        return Vec::new();
    }
    let jump = (best.len() / how_many).max(1);
    let points: Vec<[i32; 3]> = best.iter().step_by(jump).copied().collect();
    let n = points.len();
    let heading_of = |i: usize| {
        let j = (i + 1).min(n - 1);
        heading(points[j][0] - points[i][0], points[j][2] - points[i][2])
    };
    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let angle = heading_of(i);
        nodes.push(No::simple(points[i], angle, NODE_WITHOUT_LIMIT));
    }
    nodes
}

fn real_path(p: &Track, how_many: usize) -> Vec<No> {
    let mut points: Vec<[i32; 3]> = Vec::new();
    for c in p.cells_with_mesh() {
        let Some((a, b)) = c.box_in_world() else {
            continue;
        };
        let center = [
            ((a[0] + b[0]) * 0.5 * 262_144.0) as i32,
            ((a[1] + b[1]) * 0.5 * 262_144.0) as i32,
            ((a[2] + b[2]) * 0.5 * 262_144.0) as i32,
        ];
        points.push(center);
    }
    if points.len() < how_many.max(8) {
        return Vec::new();
    }
    let mut visited = vec![false; points.len()];
    let mut path: Vec<[i32; 3]> = Vec::with_capacity(points.len());
    visited[0] = true;
    path.push(points[0]);
    for _ in 1..points.len() {
        let last = path[path.len() - 1];
        let mut best = usize::MAX;
        let mut best_d = i64::MAX;
        for (i, q) in points.iter().enumerate() {
            if visited[i] {
                continue;
            }
            let d = (q[0] as i64 - last[0] as i64).pow(2) + (q[2] as i64 - last[2] as i64).pow(2);
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        visited[best] = true;
        path.push(points[best]);
    }
    let jump = (path.len() / how_many).max(1);
    let points: Vec<[i32; 3]> = path.iter().step_by(jump).take(how_many).copied().collect();
    let n = points.len();
    if n < 8 {
        return Vec::new();
    }
    let heading_of = |i: usize| {
        let j = (i + 1) % n;
        heading(points[j][0] - points[i][0], points[j][2] - points[i][2])
    };
    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let input = heading_of((i + n - 1) % n);
        let output = heading_of(i);
        let deviation = ai_sense::wrap_half(input - output).abs();
        let speed = if deviation < 0x80 {
            NODE_WITHOUT_LIMIT
        } else {
            let v = (ai_sense::SPEED_CAP_NORMAL as i64 * ai_sense::corner_speed_scale(deviation) as i64
                >> 12) as i32;
            v.clamp(0x400, ai_sense::SPEED_CAP_NORMAL)
        };
        nodes.push(No::simple(points[i], output, speed));
    }
    nodes
}

fn orientation_to(angle: i32) -> [i16; 9] {
    let th = 2.0 * std::f64::consts::PI * ((0xc00 - angle) as f64) / 4096.0;
    let s = (th.sin() * 4096.0).round() as i32;
    let c = (th.cos() * 4096.0).round() as i32;
    [c as i16, 0, s as i16, 0, 4096, 0, (-s) as i16, 0, c as i16]
}

fn car_in_node(node: &No, speed: i32) -> CarState {
    let mut car = CarState::at_rest();
    car.driver = Driver::Ai;
    car.pos = node.center;
    car.orient = orientation_to(node.angle(0));
    car.vel = [0, 0, speed];
    car.ai_speed = speed;
    car
}

#[test]
fn target_matches_with_real_nodes() {
    if skip() {
        return;
    }
    let Some(p) = track(2) else {
        eprintln!("[skip] no tracks installed");
        return;
    };
    let nodes = real_path(&p, 40);
    if nodes.is_empty() {
        eprintln!("[skip] track {} did not give enough nodes", p.name);
        return;
    }
    let cfg = ConfigAi::default();
    let mut without_limit = 0usize;
    let mut with_limit = 0usize;
    let mut in_resource = 0usize;
    for i in 0..nodes.len() {
        let mut car = car_in_node(&nodes[i], 8_000);
        car.node = i as i32;
        let mut ai = StateAi::default();
        let max_deviation = sense_track(&mut car, &cfg, &mut ai, &nodes, &EnvironmentAi::default());
        if ai.lost_line {
            assert_eq!(ai.target, 0, "node {i}: in resource mode the target is the resource speed");
            assert_eq!(ai.direction.abs(), ai_sense::STEER_CLAMP);
            in_resource += 1;
            continue;
        }
        assert!(
            ai.target >= 0 && ai.target <= cfg.speed_cap,
            "node {i}: target {}",
            ai.target
        );
        assert!(ai.direction.abs() <= ai_sense::STEER_CLAMP, "node {i}: direction");
        let expected = ai_sense::target_speed(
            nodes[i].speed,
            cfg.speed_scale,
            cfg.speed_cap,
            cfg.tires,
            cfg.reference_tire,
            cfg.smoothing_tire,
            0,
            ai.direction,
            false,
            false,
        );
        let _ = max_deviation;
        assert_eq!(ai.target, expected, "node {i}: the target follows the measured formula");
        if nodes[i].without_limit() {
            assert!(ai.target > 0, "straight → the normal ceiling is positive");
            without_limit += 1;
        } else {
            assert!(ai.target > 0 && ai.target <= nodes[i].speed, "node {i}");
            with_limit += 1;
        }
    }
    eprintln!(
        "track {}: {without_limit} straight nodes, {with_limit} with a limit, {in_resource} in resource mode",
        p.name
    );
    assert_eq!(
        without_limit + with_limit + in_resource,
        nodes.len(),
        "coherent node count"
    );
    assert!(
        without_limit + with_limit > nodes.len() / 2,
        "most nodes must give a normal target"
    );

    let straight = real_change(&p, 40);
    if straight.is_empty() {
        eprintln!("[skip] track {} has no straight of 8 cells", p.name);
        return;
    }
    let mut in_straight = 0usize;
    for (i, node) in straight.iter().enumerate().take(straight.len().saturating_sub(3)) {
        assert!(node.without_limit(), "the straight must have no limit");
        let mut car = car_in_node(node, 8_000);
        car.node = i as i32;
        let mut ai = StateAi::default();
        sense_track(&mut car, &cfg, &mut ai, &straight, &EnvironmentAi::default());
        assert_eq!(
            ai.target,
            cfg.speed_cap,
            "real straight, node {i}: target {} (expected the car's ceiling)",
            ai.target
        );
        in_straight += 1;
    }
    eprintln!("track {}: {in_straight} nodes on the longest real straight → normal ceiling", p.name);
}

#[test]
fn nose_and_heading_agree() {
    for a in [0, 0x200, 0x400, 0x600, 0x800, 0xa00, 0xc00, 0xe00] {
        let o = orientation_to(a);
        let n = nose(&o);
        let r = heading(n[0], n[2]);
        let d = ai_sense::wrap_half(r - a).abs();
        assert!(d <= 1, "angle {a} → heading {r}");
    }
}
