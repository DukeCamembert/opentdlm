//! **The 3D scene**, built with the **same code as the game**.
//!
//! This does what `lm24-app` does when it builds a race scene: the [`World`] from the installation,
//! the track `.tex` with its sky swapped for the `sky2.dat` group (the `LoadSky` step), the engine
//! scene ([`render::mount`]) and the shared translator ([`lm24_render_bevy::draw`]). What does
//! **not** come here (it lives in `lm24-app`, which is not a library): the race (physics, AI), the
//! lighting recomputed every frame and the culling of cells by the car's position (the viewer shows
//! the whole track).
//!
//! The car (when one is on the grid) sits on **slot 0 of the Practice grid**, computed the way the
//! game computes it (`lm24_engine::grid::place_in_grid` over the `.trk` nodes, aligned with
//! `track::game_alignment`), and its wheels rest on the ground with the engine pose. The wheels are
//! drawn with the game's 5 pieces (`wheels.rs`) instead of the single square from `lm24-render-bevy`.

use bevy::prelude::*;

use lm24_data::race_drawing::PassState;
use lm24_data::tex::TexFile;
use lm24_data::trk::TrkFile;
use lm24_data::trk_nodes::Table;
use lm24_engine::car::{resolve_wheel_pose, Car, InWorld, Pose, PoseParameters};
use lm24_engine::grid::{place_in_grid, GridSpacing};
use lm24_engine::ground::GroundTriangle;
use lm24_engine::render::{self, CarInScene};
use lm24_engine::world::{Textures, World};

use crate::sheet::CarSheet;
use crate::state::{SceneInfo, State};

/// Marks the interface camera (the egui one), which is never removed on a rebuild.
#[derive(Component)]
pub struct UiOverlayCamera;

/// What a rebuild removes: everything `lm24_render_bevy::draw` creates.
type FromScene = Or<(
    With<Mesh3d>,
    With<Camera3d>,
    With<DirectionalLight>,
    With<AmbientLight>,
)>;

/// Rebuilds the scene when the interface asks for it ([`State::requested`]).
///
/// The camera is reset only when the track changes (or on the first build) and when a car appears
/// where there was none (the view goes behind it): changing the car, removing it, or changing the
/// sky or the darkness keeps the camera where it is.
#[allow(clippy::too_many_arguments)]
pub fn rebuild(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<State>,
    mut reset: ResMut<crate::camera::ResetView>,
    mut wheels: ResMut<crate::wheels::SceneWheels>,
    mut effects: ResMut<crate::effects::SceneEffects>,
    old: Query<Entity, (FromScene, Without<UiOverlayCamera>, Without<ChildOf>)>,
    mut built: Local<Option<(usize, bool)>>,
) {
    if !state.requested {
        return;
    }
    state.requested = false;
    for e in &old {
        commands.entity(e).despawn();
    }
    wheels.0 = None;
    effects.0 = None;
    let start = std::time::Instant::now();
    match build(
        &mut commands,
        &mut meshes,
        &mut materials,
        &mut images,
        &state,
        &mut wheels,
        &mut effects,
    ) {
        Ok(info) => {
            info!(
                "scene built in {:.2} s: {}",
                start.elapsed().as_secs_f32(),
                info.drawing
                    .iter()
                    .map(|(k, v)| format!("{k} {v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            state.info = Some(info);
            state.error = None;
            state.builds = state.builds.wrapping_add(1);
            // (track, with a car)
            let now = (state.track, state.car.is_some());
            let new_car = now.1 && built.is_some_and(|(_, had)| !had);
            if built.is_none_or(|(track, _)| track != now.0) || new_car {
                reset.0 = true;
            }
            *built = Some(now);
        }
        Err(e) => {
            error!("scene: {e}");
            state.info = None;
            state.error = Some(e);
        }
    }
}

/// Slot 0 of the **Practice** grid (1 car, `GridSpacing::PRACTICE`) in world space, and the car's
/// front `(x, z)`. `None` if the `.trk` has no node table or the alignment does not fit.
pub fn start_place(trk: &TrkFile, world: &World) -> Option<([f32; 3], [f32; 2])> {
    let table = Table::from_trk(trk).ok()?;
    let al = lm24_engine::track::game_alignment(&table, &world.track)?;
    let place = place_in_grid(&table, 1, 0, GridSpacing::PRACTICE)?;
    let u = place.pos_u();
    let e = u.map(|v| (v / lm24_engine::track::U_PER_E as f64) as f32);
    Some((al.to_world(e), place.front()))
}

/// The orientation of an upright car facing `front = (x, z)`: a rotation about `y` with local `z`
/// forward (the same convention as `heading = atan2(o[2], o[8])` in `lm24-app`).
pub fn orientation_facing(front: [f32; 2]) -> [[f32; 3]; 3] {
    let heading = front[0].atan2(front[1]);
    let (s, c) = heading.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn build(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    state: &State,
    wheels: &mut crate::wheels::SceneWheels,
    effects: &mut crate::effects::SceneEffects,
) -> Result<SceneInfo, String> {
    let root = &state.root;
    let track = state
        .current_track()
        .ok_or_else(|| format!("no track installed in {}", root.display()))?;
    let sky_index = state.sky.and_then(|i| state.skies.get(i)).map(|c| c.index);
    let world = World::from_install_with_index(root, track.number, sky_index)
        .map_err(|e| format!("{}: {e}", track.dir_name))?;
    let data = lm24_core::game_dir::data_dir(root);
    let tex_path = data.join(&track.dir_name).join(format!("{}.tex", track.dir_name));
    let mut tex = TexFile::open(&tex_path).map_err(|e| format!("{}: {e}", tex_path.display()))?;
    // `LoadSky`: the `.tex` SKY1..5 replaced by the `sky2.dat` group (as in the game).
    // `LM24_HD_SKY=1`: the sky of `sky4.dat` (the game's *HD Sky* improvement).
    let hd_sky = std::env::var("LM24_HD_SKY").is_ok_and(|v| v.trim() == "1");
    if let Some(g) = sky_index.or(world.weather.color_index) {
        if let Err(e) = render::swap_sky_by_sky_dat(&mut tex, &data, g, hd_sky) {
            warn!("sky: could not swap group {g}: {e}");
        }
    }
    let textures = Textures::new(&tex);
    let passes = PassState::default();

    // --- The car ---------------------------------------------------------------------------
    let car: Option<Car> = match state.car.and_then(|i| state.cars.get(i)) {
        Some(k) => {
            let mut c =
                Car::from_install(root, &k.section).map_err(|e| format!("{}: {e}", k.section))?;
            // The LOD strip chosen in the panel (`LM24_CAR_LOD` wins over it, if set).
            c.forced_lod = state.car_lod;
            Some(c)
        }
        None => None,
    };
    let car_tex = lm24_data::tex_cars::CarTexFile::open(lm24_core::game_dir::cars_tex(root)).ok();
    let mut start_txt = None;
    let mut car_at = None;
    let mut heading = 0.0;
    let mut car_trk = None;
    let pose: Option<Pose> = match &car {
        Some(c) => {
            let trk =
                TrkFile::open(&track.trk).map_err(|e| format!("{}: {e}", track.trk.display()))?;
            let (point, front, source) = match start_place(&trk, &world) {
                Some((p, f)) => (p, f, "slot 0 of the Practice grid (.trk nodes)"),
                None => match world.start {
                    Some(p) => (p.point, p.direction, ".ls cameras (the track has no nodes)"),
                    None => {
                        let (center, _) = world_box(&world);
                        (center.to_array(), [0.0, 1.0], "box centre (no nodes, no .ls)")
                    }
                },
            };
            let mut in_world = InWorld::standing([
                point[0],
                point[1] + c.origin_height_above_road(),
                point[2],
            ]);
            in_world.orientation = orientation_facing(front);
            let ground: Vec<GroundTriangle> = world
                .track
                .cells
                .iter()
                .flat_map(|cell| cell.triangles.iter().copied())
                .collect();
            let pose = resolve_wheel_pose(
                &c.wheel_positions(),
                &in_world,
                &ground,
                &PoseParameters::from_car(c),
            );
            start_txt = Some(format!("{source} · wheels on the ground {}/4", pose.wheels_in_ground));
            car_at = Some(Vec3::from(in_world.origin));
            heading = front[0].atan2(front[1]);
            car_trk = Some(trk);
            Some(pose)
        }
        None => None,
    };
    if car.is_some() && car_tex.is_none() {
        return Err("could not open lmcars.tex (the car textures)".to_string());
    }
    let cars: Vec<CarInScene<'_>> = match (&car, &pose, &car_tex) {
        (Some(c), Some(p), Some(t)) => vec![CarInScene {
            car: c,
            pose: p,
            textures: t,
            index: 0,
        }],
        _ => Vec::new(),
    };

    // --- The engine scene and the shared translator (the same as the game) -----------------
    let scene = render::mount(&world, &textures, &cars, state.darkness, &passes);
    let r = lm24_render_bevy::draw(commands, meshes, materials, images, &world, &tex, &scene, &cars);
    // The game's wheels (5 pieces per wheel) instead of `draw`'s single square.
    if let (Some(c), Some(p), Some(t), Some(trk)) = (&car, &pose, &car_tex, &car_trk) {
        wheels.0 = Some(crate::wheels::build(
            commands,
            meshes,
            materials,
            images,
            &world,
            state.darkness,
            trk,
            &tex,
            c,
            t,
            &p.in_world,
            state.brakes,
        ));
        // Headlights and damage (`effects.rs`).
        if let Some(k) = state.car.and_then(|i| state.cars.get(i)) {
            effects.0 = Some(crate::effects::build(
                commands,
                meshes,
                materials,
                images,
                root,
                &k.section,
                trk,
                &tex,
                c,
                &p.in_world,
            ));
        }
    }

    let mut drawing = vec![
        ("Track groups", r.groups.to_string()),
        ("Track faces", r.faces.to_string()),
        ("Edge panels", r.panels.to_string()),
        ("Sky quads", r.sky.to_string()),
        ("No texture", r.without_response.to_string()),
    ];
    if car.is_some() {
        drawing.extend([
            ("Car faces", r.car_faces.to_string()),
            ("  paint", r.paint_faces.to_string()),
            ("  smooth", r.smooth_faces.to_string()),
            ("  transparent", r.transparent_faces.to_string()),
            ("  skipped (duplicates)", r.skipped_faces.to_string()),
            ("  flipped triangles (stored plane)", r.flipped_triangles.to_string()),
            ("Wheels (5 pieces each)", r.wheels.to_string()),
        ]);
    }
    let sheet = car
        .as_ref()
        .map(|c| CarSheet::read(root, c, state.frontend.as_ref(), car_tex.as_ref()));

    Ok(SceneInfo {
        drawing,
        scene: scene.summary(),
        start: start_txt,
        sheet,
        center: Vec3::from(r.center),
        radius: r.radius.max(1.0),
        car_at,
        heading,
    })
}

/// The centre and radius of the world box (no box: the origin and 1).
fn world_box(world: &World) -> (Vec3, f32) {
    world
        .track
        .world_box()
        .map(|(mn, mx)| {
            let (a, b) = (Vec3::from(mn), Vec3::from(mx));
            ((a + b) * 0.5, (b - a).length() * 0.5)
        })
        .unwrap_or((Vec3::ZERO, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_orientation_puts_local_z_forward() {
        for front in [[0.0f32, 1.0], [1.0, 0.0], [-0.6, -0.8]] {
            let m = orientation_facing(front);
            // The local `z` column (R · (0,0,1)) must be the front.
            let z = [m[0][2], m[1][2], m[2][2]];
            assert!((z[0] - front[0]).abs() < 1e-5, "{front:?} -> {z:?}");
            assert!((z[2] - front[1]).abs() < 1e-5, "{front:?} -> {z:?}");
            assert!(z[1].abs() < 1e-6);
        }
    }

    /// With the installation: on every track, LMCAR02 on slot 0 of the Practice grid rests all 4
    /// wheels on the ground (proves, without a window, that the place and heading are on the road).
    #[test]
    fn the_car_rests_4_wheels_on_the_start_of_every_track() {
        let root = crate::state::game_root();
        let tracks = lm24_core::game_dir::tracks(&root);
        let Ok(car) = Car::from_install(&root, "LMCAR02") else {
            eprintln!("no installation at {}: test skipped", root.display());
            return;
        };
        let mut seen = 0;
        for t in &tracks {
            let world = World::from_install(&root, t.number).expect("world");
            let trk = TrkFile::open(&t.trk).expect("trk");
            let Some((point, front)) = start_place(&trk, &world) else {
                panic!("{}: no start place from the nodes", t.dir_name);
            };
            let mut in_world = InWorld::standing([
                point[0],
                point[1] + car.origin_height_above_road(),
                point[2],
            ]);
            in_world.orientation = orientation_facing(front);
            let ground: Vec<GroundTriangle> = world
                .track
                .cells
                .iter()
                .flat_map(|c| c.triangles.iter().copied())
                .collect();
            let pose = resolve_wheel_pose(
                &car.wheel_positions(),
                &in_world,
                &ground,
                &PoseParameters::from_car(&car),
            );
            println!(
                "{}: start {:.2?} front {:.3?} wheels on the ground {}/4",
                t.dir_name, point, front, pose.wheels_in_ground
            );
            assert_eq!(pose.wheels_in_ground, 4, "{}", t.dir_name);
            seen += 1;
        }
        println!("{seen} tracks with the car resting");
    }

    #[test]
    fn the_heading_matches_the_game_convention() {
        // `heading = atan2(o[2], o[8])` (`lm24-app`), with `o` the matrix by rows.
        let m = orientation_facing([0.6, 0.8]);
        let heading = m[0][2].atan2(m[2][2]);
        assert!((heading - 0.6f32.atan2(0.8)).abs() < 1e-6);
    }
}
