//! The 8 texture observations made on screen that do not match the engine's rule, classified by
//! area and geometry.
//!
//! From `track02.trk` it computes, per id, the area (sum of the triangles), the X×Z box and the
//! number of triangles and cells:
//!
//! - `length = max(box_x, box_z)`, `thickness = area / length`;
//! - length ≤ 5 u → compact object (only 42);
//! - thickness < 0.3 u and area < 15 u² → strip/barrier (34, 5, 105, 69);
//! - the rest is ground.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lm24_data::trk::TrkFile;

struct Est {
    tri: usize,
    cells: usize,
    area: f32,
    box_x: f32,
    box_z: f32,
}

impl Est {
    fn length(&self) -> f32 {
        self.box_x.max(self.box_z)
    }
    fn thickness(&self) -> f32 {
        if self.length() > 0.0 {
            self.area / self.length()
        } else {
            0.0
        }
    }
}

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn measure(trk: &TrkFile) -> BTreeMap<i32, Est> {
    let records = trk.cell_records();
    let meshes = trk.cell_meshes();
    let mut by_id: BTreeMap<i32, Vec<([[f32; 3]; 3], usize)>> = BTreeMap::new();
    for (ci, m) in meshes.iter().enumerate() {
        let Some(rec) = records.iter().find(|r| r.offset == m.record_offset) else {
            continue;
        };
        let (dx, dz) = (2.0 * rec.row as f32, 2.0 * rec.col as f32);
        let placed: Vec<[f32; 3]> = m
            .world_vertices()
            .map(|v| [v[0] + dx, v[1], v[2] + dz])
            .collect();
        for f in &m.faces {
            let Some(vs) = m.face_vertices.get(f.first..f.first + 3) else {
                continue;
            };
            let idx = [vs[0].position, vs[1].position, vs[2].position];
            if idx.iter().any(|&p| p >= placed.len()) {
                continue;
            }
            let t = [placed[idx[0]], placed[idx[1]], placed[idx[2]]];
            by_id.entry(f.extra[1]).or_default().push((t, ci));
        }
    }
    let mut est = BTreeMap::new();
    for (id, list) in &by_id {
        let (mut ax, mut bx, mut az, mut bz) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        let mut area = 0.0f32;
        let mut cells: Vec<usize> = Vec::new();
        for (t, ci) in list {
            for p in t {
                ax = ax.min(p[0]);
                bx = bx.max(p[0]);
                az = az.min(p[2]);
                bz = bz.max(p[2]);
            }
            let (a, b, c) = (t[0], t[1], t[2]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cr = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            area += 0.5 * (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
            if !cells.contains(ci) {
                cells.push(*ci);
            }
        }
        est.insert(
            *id,
            Est {
                tri: list.len(),
                cells: cells.len(),
                area,
                box_x: bx - ax,
                box_z: bz - az,
            },
        );
    }
    est
}

#[test]
fn eight_differences_are_strips_ground_or_one_small_object() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let trk = TrkFile::open(root.join("Data/track02/track02.trk"))
        .expect("track02.trk should open");
    let est = measure(&trk);

    let eight = [
        (4, "OHIL", "X-GRASS2"),
        (5, "OTENT2", "OKURB1"),
        (52, "OBROCK1", "X-GRASS3"),
        (105, "X-GRASS2", "SANDBLEN"),
        (107, "X-GRASS3", "X-GRASS2"),
        (34, "AD-MODI1", "A_BAR1"),
        (42, "O_POLE", "A_BARRER"),
        (69, "A_BAR1", "A_BARRER"),
    ];
    for (id, obs, engine) in eight {
        let e = est.get(&id).unwrap_or_else(|| panic!("id {id} without geometry"));
        eprintln!(
            "NOTE: id {id}: {obs} vs {engine} — {} tris, {} cells, area {:.1} u², box {:.1}×{:.1} u, thickness {:.2} u",
            e.tri,
            e.cells,
            e.area,
            e.box_x,
            e.box_z,
            e.thickness()
        );
    }

    let e34 = &est[&34];
    assert!(e34.area < 3.0 && e34.length() > 50.0);
    assert!(e34.thickness() < 0.1, "34: thickness {:.3}", e34.thickness());

    let e5 = &est[&5];
    assert!(e5.area < 3.0 && e5.length() > 20.0);
    assert!(e5.thickness() < 0.1, "5: thickness {:.3}", e5.thickness());

    let e105 = &est[&105];
    assert!(e105.area < 10.0 && e105.length() > 50.0);
    assert!(e105.thickness() < 0.3, "105: thickness {:.3}", e105.thickness());

    let e69 = &est[&69];
    assert!(e69.area < 20.0 && e69.length() > 50.0);
    assert!(e69.thickness() < 0.3, "69: thickness {:.3}", e69.thickness());

    for id in [4, 52, 107] {
        let e = &est[&id];
        assert!(e.area > 20.0, "id {id}: area {:.1}", e.area);
    }

    let e42 = &est[&42];
    assert!(e42.length() <= 5.0, "42: {:.1} u", e42.length());
    assert!(e42.area < 1.0, "42: area {:.2} u²", e42.area);

    for id in [34, 5, 105, 69] {
        assert!(est[&id].thickness() < 0.3, "id {id}");
    }
    eprintln!(
        "NOTE: 34/5/105/69 = strips (barrier/kerb/line/rail); 4/52/107 = ground; 42 = small object (0.2 u²)."
    );
}
