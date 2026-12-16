//! The walk of the wheel resource (`FUN_00445c20`, `lm24_data::resource_wheel`) against the real
//! meshes of `track02`. Without the installation the test passes with a note.
//!
//! For each floor or ceiling face (`|n.y| > 0x800`), a vertical segment through its centre must
//! give a hit from the root of the BSP. The hit may be another face.

use std::path::PathBuf;

use lm24_data::resource_wheel::wheel_crossing;
use lm24_data::trk::TrkFile;

fn trk02() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let p = root.join("Data").join("track02").join("track02.trk");
    p.is_file().then_some(p)
}

#[test]
fn segment_by_center_of_each_ground_face_hits() {
    let Some(p) = trk02() else {
        eprintln!("no installation: test skipped");
        return;
    };
    let t = TrkFile::open(&p).expect("track02.trk");
    let (mut tested, mut negative, mut hits, mut own) = (0usize, 0usize, 0usize, 0usize);
    let (mut faces, mut without_root) = (0usize, 0usize);
    for m in t.cell_meshes() {
        faces += m.faces.len();
        let Some(root) = m.bsp_root.and_then(|r| u16::try_from(r).ok()) else {
            without_root += 1;
            continue;
        };
        for (i, f) in m.faces.iter().enumerate() {
            let ny = i32::from(f.plane[1]);
            if ny.abs() <= 0x800 {
                continue;
            }
            let s = ny.signum();
            let end = m.faces.get(i + 1).map_or(m.face_vertices.len(), |g| g.first);
            let idx: Vec<usize> = (f.first..end).map(|k| m.face_vertices[k].position).collect();
            if idx.len() < 3 {
                continue;
            }
            let n = idx.len() as i32;
            let c = [0, 1, 2].map(|e| idx.iter().map(|&v| m.vertices[v][e]).sum::<i32>() / n);
            tested += 1;
            if s < 0 {
                negative += 1;
            }
            let mut h = None;
            wheel_crossing(&m, root, [c[0], c[1] + s, c[2]], [c[0], c[1] - 8 * s, c[2]], &mut h);
            if let Some(h) = h {
                hits += 1;
                if h.face == i {
                    own += 1;
                }
            }
        }
    }
    println!(
        "track02: {faces} faces, {tested} floor/ceiling ({negative} with n.y < 0), {hits} with a hit ({own} on the face itself), {without_root} meshes without a root"
    );
    assert!(tested > 1000, "floor faces: {tested}");
    assert_eq!(hits, tested, "faces without a hit: {}", tested - hits);
}

#[test]
fn grid_base_and_measure_in_game() {
    use lm24_data::resource_wheel::GridMeshes;
    let Some(p) = trk02() else {
        eprintln!("no installation: test skipped");
        return;
    };
    let t = TrkFile::open(&p).expect("track02.trk");
    let g = GridMeshes::from_trk(&t).expect("meshes");
    assert_eq!((g.grid.base_x, g.grid.base_z), (-421_651, -146_342));
    assert_eq!((g.grid.n_x, g.grid.n_z), (t.dims.0 as i32, t.dims.1 as i32));
    let (mut tested, mut hits) = (0usize, 0usize);
    for k in 0..(t.dims.0 * t.dims.1) as usize {
        let Some(c) = g.cell_k(k) else { continue };
        for (i, f) in c.mesh.faces.iter().enumerate().step_by(7) {
            let ny = i32::from(f.plane[1]);
            if ny.abs() <= 0x800 {
                continue;
            }
            let s = ny.signum();
            let end = c.mesh.faces.get(i + 1).map_or(c.mesh.face_vertices.len(), |h| h.first);
            let idx: Vec<usize> = (f.first..end).map(|q| c.mesh.face_vertices[q].position).collect();
            let n = idx.len() as i32;
            let m = [0, 1, 2].map(|e| idx.iter().map(|&v| c.mesh.vertices[v][e]).sum::<i32>() / n);
            let w = [0, 1, 2].map(|e| m[e] + c.pos[e]);
            tested += 1;
            if g.resource([w[0], w[1] + s, w[2]], [w[0], w[1] - 8 * s, w[2]]).is_some() {
                hits += 1;
            }
        }
    }
    println!("track02 through the resource: {hits}/{tested}");
    assert!(tested > 1000);
    assert_eq!(hits, tested);
}
