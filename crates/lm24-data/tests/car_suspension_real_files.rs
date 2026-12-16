//! Tests of the geometric suspension (`lm24_data::car_suspension`) against the real files.
//!
//! `WheelGroundContact` (`0x442250`) works on the tile already in memory. These tests read the real
//! `.trk` and confirm the two properties it relies on: the faces (`[mesh+0xc4]`, step `0x1c`) have
//! unit normals, and the grid that `WheelContactFallback` (`0x442c30`) scans has a constant column
//! offset.

use std::path::PathBuf;

use lm24_data::trk::TrkFile;

const TRACKS: [u32; 14] = [2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 15, 16, 18, 19];

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn track_file(root: &std::path::Path, n: u32) -> PathBuf {
    root.join(format!("Data/track{n:02}/track{n:02}.trk"))
}

#[test]
fn trk_faces_has_unit_normal_that_contact_uses() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; suspension test skipped.");
        return;
    };
    let target = 4096i64 * 4096i64;
    let mut tracks = 0usize;
    let mut faces = 0usize;
    let mut unit = 0usize;
    for n in TRACKS {
        let p = track_file(&root, n);
        let Ok(trk) = TrkFile::open(&p) else {
            continue;
        };
        tracks += 1;
        for mesh in trk.cell_meshes() {
            for f in &mesh.faces {
                let [x, y, z, _d] = f.plane;
                let l = (x as i64) * (x as i64)
                    + (y as i64) * (y as i64)
                    + (z as i64) * (z as i64);
                faces += 1;
                if (l - target).abs() <= target * 2 / 100 {
                    unit += 1;
                }
            }
        }
    }
    assert_eq!(tracks, TRACKS.len(), "the 14 tracks of the game");
    assert!(faces > 100_000, "faces measured: {faces}");
    assert_eq!(faces, unit, "all {faces} normals are unit length in Q12");
}

#[test]
fn trk_grid_moves_0x2000_per_column() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; suspension test skipped.");
        return;
    };
    let mut tracks = 0usize;
    for n in TRACKS {
        let p = track_file(&root, n);
        let Ok(trk) = TrkFile::open(&p) else {
            continue;
        };
        let meshes = trk.cell_meshes();
        if meshes.is_empty() {
            continue;
        }
        tracks += 1;
        let residue = meshes[0].unknown0.rem_euclid(0x2000);
        for m in &meshes {
            assert_eq!(
                m.unknown0.rem_euclid(0x2000),
                residue,
                "track{n:02}: the column residue must be constant"
            );
        }
        let base = meshes.iter().map(|m| m.unknown0).min().unwrap() - residue;
        for m in &meshes {
            let col = (m.unknown0 - base) / 0x2000;
            assert!(col >= 0, "track{n:02}: negative column ({col})");
        }
    }
    assert_eq!(tracks, TRACKS.len(), "the 14 tracks have meshes");
}

