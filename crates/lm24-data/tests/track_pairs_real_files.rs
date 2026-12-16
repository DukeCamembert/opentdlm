//! Tests of the 6 pairs of tracks that share a shape, against the real files. They assert counts,
//! boxes and percentages, never literal geometry; without the installation they pass with a note.
//!
//! 1. the two `.trk` of each pair have the same grid (`dims`);
//! 2. their footprint (X-Z) matches as it is, and not under any mirror or 90°/270° rotation:
//!    the layout is the same, not reversed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lm24_data::trk::TrkFile;

const PAIRS: [(&str, &str); 6] = [
    ("02", "12"),
    ("03", "13"),
    ("05", "15"),
    ("06", "16"),
    ("08", "18"),
    ("09", "19"),
];

const STEP_FP: i64 = 0x2000;

const Q_TOL: i64 = 64;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn trk(root: &Path, n: &str) -> Option<TrkFile> {
    let p = root.join(format!("Data/track{n}/track{n}.trk"));
    TrkFile::open(p).ok()
}

fn world_vertices(t: &TrkFile, q: i64) -> Vec<[i64; 3]> {
    let mut out = Vec::new();
    for rec in t.cell_records() {
        let Some(m) = rec.mesh(t.bytes()) else { continue };
        let dx = STEP_FP * rec.row as i64;
        let dz = STEP_FP * rec.col as i64;
        for v in &m.vertices {
            out.push([
                (v[0] as i64 + dx).div_euclid(q),
                (v[1] as i64).div_euclid(q),
                (v[2] as i64 + dz).div_euclid(q),
            ]);
        }
    }
    out
}

fn multiset(pts: &[[i64; 3]]) -> BTreeMap<[i64; 3], usize> {
    let mut m = BTreeMap::new();
    for p in pts {
        *m.entry(*p).or_insert(0) += 1;
    }
    m
}

fn intersection(a: &BTreeMap<[i64; 3], usize>, b: &BTreeMap<[i64; 3], usize>) -> usize {
    let (p, g) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    p.iter().map(|(k, n)| g.get(k).map_or(0, |m| (*n).min(*m))).sum()
}

fn occupancy(pts: &[[i64; 3]], q: i64) -> BTreeSet<(i64, i64)> {
    let (mut mnx, mut mnz) = (i64::MAX, i64::MAX);
    for p in pts {
        mnx = mnx.min(p[0]);
        mnz = mnz.min(p[2]);
    }
    pts.iter()
        .map(|p| ((p[0] - mnx).div_euclid(q), (p[2] - mnz).div_euclid(q)))
        .collect()
}

fn iou(pts_a: &[[i64; 3]], pts_b: &[[i64; 3]], q: i64) -> f64 {
    let a = occupancy(pts_a, q);
    let b = occupancy(pts_b, q);
    let inter = a.intersection(&b).count() as f64;
    let union = a.union(&b).count().max(1) as f64;
    inter / union
}

fn mirror(pts: &[[i64; 3]], axis_x: bool, axis_z: bool) -> Vec<[i64; 3]> {
    pts.iter()
        .map(|p| {
            [
                if axis_x { -p[0] } else { p[0] },
                p[1],
                if axis_z { -p[2] } else { p[2] },
            ]
        })
        .collect()
}

fn rotate(pts: &[[i64; 3]], quarters: u8) -> Vec<[i64; 3]> {
    pts.iter()
        .map(|p| match quarters % 4 {
            1 => [p[2], p[1], -p[0]],
            2 => [-p[0], p[1], -p[2]],
            3 => [-p[2], p[1], p[0]],
            _ => *p,
        })
        .collect()
}

#[test]
fn six_pairs_has_same_layout_not_mirrored() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut seen = 0usize;
    for (a, b) in PAIRS {
        let (Some(ta), Some(tb)) = (trk(&root, a), trk(&root, b)) else {
            eprintln!("NOTE: pair {a}/{b} missing; skipped.");
            continue;
        };
        seen += 1;

        assert_eq!(ta.dims, tb.dims, "pair {a}/{b}: different grid");

        let pa = world_vertices(&ta, 1);
        let pb = world_vertices(&tb, 1);
        assert!(!pa.is_empty() && !pb.is_empty(), "pair {a}/{b}: no meshes");

        let id = iou(&pa, &pb, 0x400);
        assert!(
            id >= 0.85,
            "pair {a}/{b}: IoU of the identity {:.1}% (expected ≥ 85%)",
            100.0 * id
        );
        let mut best_other = 0.0f64;
        for (ex, ez) in [(true, false), (false, true), (true, true)] {
            best_other = best_other.max(iou(&mirror(&pb, ex, ez), &pa, 0x400));
        }
        for k in [1u8, 3u8] {
            best_other = best_other.max(iou(&rotate(&pb, k), &pa, 0x400));
        }
        assert!(
            best_other < 0.50 && id > best_other + 0.4,
            "pair {a}/{b}: identity {:.1}% vs best mirror/rotation {:.1}% (the identity should win by far)",
            100.0 * id,
            100.0 * best_other
        );

        let qa = world_vertices(&ta, Q_TOL);
        let qb = world_vertices(&tb, Q_TOL);
        let inter = intersection(&multiset(&qa), &multiset(&qb));
        let frac = inter as f64 / qa.len().max(qb.len()) as f64;
        eprintln!(
            "NOTE: pair {a}/{b}: IoU(0.25 u) {:.1}%, best mirror/rotation {:.1}%, vertices at 1/64 u {:.1}% ({inter}/{})",
            100.0 * id,
            100.0 * best_other,
            100.0 * frac,
            qa.len().max(qb.len())
        );
        assert!(
            frac >= 0.85,
            "pair {a}/{b}: only {:.1}% of the vertices coincide at 1/64 u",
            100.0 * frac
        );
    }
    assert_eq!(seen, 6, "expected the 6 pairs");
}

#[test]
fn pair_placing_matches_with_column_field() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for (a, b) in PAIRS {
        for n in [a, b] {
            let Some(t) = trk(&root, n) else { continue };
            let mut residues = BTreeSet::new();
            let mut meshes = 0usize;
            for rec in t.cell_records() {
                let Some(m) = rec.mesh(t.bytes()) else { continue };
                residues.insert(m.unknown0 as i64 - rec.col as i64 * STEP_FP);
                meshes += 1;
            }
            assert!(meshes > 0, "track{n}: no mesh");
            assert_eq!(
                residues.len(),
                1,
                "track{n}: the residue `unknown0 − column×0x2000` should be a single constant, got {}",
                residues.len()
            );
        }
    }
}
