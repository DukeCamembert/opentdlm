//! World tests against the installed game files. Skipped without a game installation.
//!
//! They check that the world of each of the 14 tracks can be built, that cells are placed by their
//! order (with the `unknown0` field as an independent witness), that ground contact works, and that
//! no face or panel is left without a texture.

use std::path::{Path, PathBuf};

use lm24_data::tex::TexFile;
use lm24_data::trk::TrkFile;

use lm24_engine::ground::{wheel_contact, GroundTriangle};
use lm24_engine::world::{face_texture, panel_texture, Weather, World, Track, Textures};

fn root() -> Option<PathBuf> {
    let root = lm24_core::game_dir::root();
    lm24_core::game_dir::exists(&root).then_some(root)
}

struct InstalledTrack {
    number: u32,
    trk: PathBuf,
    tex: PathBuf,
}

fn tracks() -> Option<Vec<InstalledTrack>> {
    let root = root()?;
    let out: Vec<InstalledTrack> = lm24_core::game_dir::tracks(&root)
        .into_iter()
        .map(|t| {
            let tex = t.trk.parent().unwrap_or(Path::new(".")).join(format!("{}.tex", t.dir_name));
            InstalledTrack {
                number: t.number,
                trk: t.trk,
                tex,
            }
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

#[test]
fn world_mount_if_leave_of_any_track() {
    let Some(tracks) = tracks() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let mut total_cells = 0usize;
    let mut total_meshes = 0usize;
    let mut total_tri = 0usize;
    let mut total_panels = 0usize;
    for p in &tracks {
        let t = TrkFile::open(&p.trk).unwrap_or_else(|e| panic!("{}: {e}", p.trk.display()));
        let track = Track::from_trk(&t);
        let (n, m) = track.dims;
        assert_eq!(
            track.cells.len(),
            (n * m) as usize,
            "{}: number of cells",
            p.trk.display()
        );
        assert_eq!(track.this_step, 2.0);

        let mut residues = std::collections::BTreeSet::new();
        let mut meshes = 0usize;
        for (k, c) in track.cells.iter().enumerate() {
            let k = k as u32;
            assert_eq!(c.index, k as usize, "{}: index {k}", p.trk.display());
            assert_eq!((c.line, c.column), (k / m, k % m), "{}: cell {k}", p.trk.display());
            assert_eq!(
                c.label,
                lm24_data::trk::cell_label(c.column, c.line),
                "{}: label of cell {k}",
                p.trk.display()
            );
            let rec = &t.cell_records()[k as usize];
            if let Some(g) = t.cell_position_in_game(rec) {
                if c.column_coordinate.is_some() {
                    assert_eq!(
                        c.origin,
                        g.map(|v| v as f32 / 4096.0),
                        "{}: the origin must be the cell position in the game",
                        p.trk.display()
                    );
                }
            }
            let grid = [
                track.displacement_x + 2.0 * c.line as f32,
                track.displacement_z + 2.0 * c.column as f32,
            ];
            assert!(
                (c.origin[0] - grid[0]).abs() < 1e-2 && (c.origin[2] - grid[1]).abs() < 1e-2,
                "{}: cell {k} falls outside the grid: {:?} against {grid:?}",
                p.trk.display(),
                c.origin
            );
            if let Some(field) = c.column_coordinate {
                meshes += 1;
                residues.insert(field as i64 - c.column as i64 * 0x2000);
            }
        }
        assert_eq!(
            residues.len(),
            1,
            "{}: the residue `column_coordinate − column×0x2000` should be a single constant, got {:?}",
            p.trk.display(),
            residues
        );
        assert!(meshes > 0, "{}: no cell with a mesh", p.trk.display());

        for c in track.cells_with_mesh() {
            assert!(!c.vertices.is_empty());
            for v in &c.vertices {
                assert!(v.iter().all(|x| x.is_finite()), "{}: non-finite vertex", p.trk.display());
            }
            for tri in &c.triangles {
                assert!(
                    tri.plane.unit_normal(),
                    "{}: non-unit normal {:?}",
                    p.trk.display(),
                    tri.plane_q12
                );
                assert!(tri.indices.iter().all(|&i| (i as usize) < c.vertices.len()));
            }
            let (min, max) = c.box_in_world().expect("has a mesh");
            assert!(min[0] <= max[0] && min[1] <= max[1] && min[2] <= max[2]);
        }
        let (mn, mx) = track.world_box().expect("there should be meshes");
        assert!(mn[0] < mx[0] && mn[2] < mx[2]);

        let tex = TexFile::open(&p.tex).ok();
        assert!(
            tex.is_some(),
            "{}: the track .tex did not open",
            p.tex.display()
        );
        let catalog = tex.as_ref().map(Textures::new);
        let mut without_response = 0usize;
        let mut faces = 0usize;
        for c in track.cells_with_mesh() {
            for tri in &c.triangles {
                faces += 1;
                match face_texture(&track.materials, tri.material) {
                    Some(i) => {
                        if let Some(cat) = &catalog {
                            assert!(
                                i < cat.n(),
                                "{}: the face resolves index {i}, outside the .tex ({} textures)",
                                p.trk.display(),
                                cat.n()
                            );
                        }
                    }
                    None => without_response += 1,
                }
            }
        }
        assert_eq!(
            without_response, 0,
            "{}: {without_response}/{faces} faces without texture",
            p.trk.display()
        );

        assert!(!track.panels.is_empty(), "{}: no panels", p.trk.display());
        for q in &track.panels {
            let id = q.texture.expect("0 panels without material");
            let i = panel_texture(id).expect("the id must be ≥ 99");
            if let Some(cat) = &catalog {
                assert!(
                    i < cat.n(),
                    "{}: the panel resolves {i}, outside the .tex ({} textures)",
                    p.trk.display(),
                    cat.n()
                );
            }
        }

        eprintln!(
            "NOTE: track{:02} \"{}\" {}×{} = {} cells, {meshes} with a mesh, {faces} flat faces, {} panels",
            p.number,
            track.name,
            n,
            m,
            track.cells.len(),
            track.panels.len()
        );
        total_cells += track.cells.len();
        total_meshes += meshes;
        total_tri += track.n_triangles();
        total_panels += track.panels.len();
    }
    eprintln!(
        "NOTE: {} tracks, {total_cells} cells, {total_meshes} with a mesh, {total_tri} ground triangles, {total_panels} panels.",
        tracks.len()
    );
    assert!(total_tri > 0);
    assert!(total_panels > 0);
}

#[test]
fn contact_ground_geometry_in_all_tracks() {
    let Some(tracks) = tracks() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let mut proved = 0usize;
    for p in &tracks {
        let t = TrkFile::open(&p.trk).expect("should open");
        let track = Track::from_trk(&t);
        let cel = track
            .cells_with_mesh()
            .find(|c| !c.triangles.is_empty())
            .unwrap_or_else(|| panic!("{}: no mesh with triangles", p.trk.display()));
        let tri: GroundTriangle = cel.triangles[0];
        let center = tri.center();

        let a = [
            center[0] + tri.plane.normal[0],
            center[1] + tri.plane.normal[1],
            center[2] + tri.plane.normal[2],
        ];
        let b = [
            center[0] - tri.plane.normal[0],
            center[1] - tri.plane.normal[1],
            center[2] - tri.plane.normal[2],
        ];
        let c = wheel_contact(std::slice::from_ref(&tri), a, b)
            .unwrap_or_else(|| panic!("{}: the triangle gave no contact", p.trk.display()));
        assert!((c.point[0] - center[0]).abs() < 1e-3, "{:?} vs {center:?}", c.point);
        assert!((c.point[1] - center[1]).abs() < 1e-3);
        assert!((c.point[2] - center[2]).abs() < 1e-3);
        assert!(
            (c.t_q12 - 0x800).abs() <= 1,
            "{}: the crossing parameter ({}) should be 0x800",
            p.trk.display(),
            c.t_q12
        );
        assert_eq!(c.material, tri.material);

        let c2 = track
            .wheel_contact(a, b)
            .unwrap_or_else(|| panic!("{}: the track did not find the ground", p.trk.display()));
        assert!((0.0..=1.0).contains(&c2.t));
        assert!(c2.point.iter().all(|x| x.is_finite()));
        assert!(c2.material_code <= 11, "the material code is 0..11 in the .trk files");
        proved += 1;
    }
    eprintln!("NOTE: ground contact on {proved} tracks.");
    assert_eq!(proved, tracks.len());
}

#[test]
fn install_weather_does_not_enter_in_panic() {
    let Some(root) = root() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let data = lm24_core::game_dir::data_dir(&root);
    let weather = Weather::from_install(&data, 0);
    eprintln!(
        "NOTE: weather: time {}:{:02}:{:02}, condition {:?}, sky (slot 28) {:?}, clear {:?}, sun {:?}, fog {:?}",
        weather.hour().0,
        weather.hour().1,
        weather.hour().2,
        weather.condition,
        weather.sky,
        weather.clear,
        weather.sun,
        weather.fog
    );
    if let (Ok(set), Some(name)) = (
        lm24_data::colour::ColourSet::load(data.join("Colour")),
        weather.condition.as_deref(),
    ) {
        let target = name.to_ascii_lowercase();
        for i in set.indices() {
            let n = set.name(i).unwrap_or("?");
            if n.to_ascii_lowercase().contains(&target) {
                eprintln!(
                    "NOTE: sky for \"{name}\" → track.co{i} \"{n}\", slot 28 {:?}",
                    set.get(i).and_then(|c| c.rgb_at(28))
                );
            }
        }
    }
    if data.join("Weather").join("june.ws").is_file() {
        assert!(weather.fog.is_some(), "june.ws exists but gave no fog");
    }
    assert!(weather.hour().0 < 24);
}

#[test]
fn track_07_complete_world() {
    let Some(root) = root() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let world = World::from_install(&root, 7).expect("track 07 should be built");
    eprintln!("NOTE: track07 dims = {:?}", world.track.dims);
    assert_eq!(
        world.track.dims.0 * world.track.dims.1,
        78 * 41,
        "Le Mans: the grid is 78 × 41"
    );
    assert_eq!(world.track.name, "TRACK07");
    assert!(!world.track.panels.is_empty());
    assert!(world.track.n_triangles() > 0);
    assert!(World::from_install(&root, 99).is_err());
}

#[test]
fn tex_sky2_dat_swap_sky_group() {
    let Some(root) = root() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let data = lm24_core::game_dir::data_dir(&root);
    let Ok(mut tex) = TexFile::open(data.join("track02").join("track02.tex")) else {
        return;
    };
    let i = tex
        .textures
        .iter()
        .position(|t| t.name().eq_ignore_ascii_case("SKY1"))
        .expect("SKY1 no .tex");
    let before = tex.decode_base_rgba8(&tex.textures[i]).unwrap();
    let n = lm24_engine::render::swap_sky_by_sky_dat(&mut tex, &data, 4, false).unwrap();
    assert_eq!(n, 5);
    let after = tex.decode_base_rgba8(&tex.textures[i]).unwrap();
    assert_eq!(before.len(), after.len());
    assert_ne!(before, after, "SKY1 must come from sky2.dat");
    assert!(after.chunks(4).all(|p| p[0] & 7 == 0 && p[1] & 3 == 0 && p[2] & 7 == 0));

    let weather = Weather::from_install_with_index(&data, 0, Some(4));
    let co4 = lm24_data::colour::ColourSet::load(data.join("Colour"))
        .ok()
        .and_then(|s| s.get(4).and_then(|c| c.rgb_at(28)));
    assert_eq!(weather.sky.map(|c| (c.r, c.g, c.b)), co4.map(|c| (c.r, c.g, c.b)));
}

/// *HD Sky* (improvement): the same `sky4.dat` group replaces the 5 `SKY*` at twice the size.
#[test]
fn sky4_dat_group_replaces_sky_at_twice_the_size() {
    let Some(root) = root() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let data = lm24_core::game_dir::data_dir(&root);
    let Ok(mut tex) = TexFile::open(data.join("track02").join("track02.tex")) else {
        return;
    };
    let i = tex
        .textures
        .iter()
        .position(|t| t.name().eq_ignore_ascii_case("SKY1"))
        .expect("SKY1 in the .tex");
    let (w, h) = (tex.textures[i].width, tex.textures[i].height);
    let n = lm24_engine::render::swap_sky_by_sky_dat(&mut tex, &data, 4, true).unwrap();
    assert_eq!(n, 5);
    let t = &tex.textures[i];
    assert_eq!((t.width, t.height), (w * 2, h * 2));
    let px = tex.decode_base_rgba8(t).unwrap();
    assert_eq!(px.len(), (w * 2 * h * 2 * 4) as usize);
}
