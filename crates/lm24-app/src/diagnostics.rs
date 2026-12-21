//! A diagnostic tool for the drawing, per ENTITY: for each mesh of each car it prints the
//! transform, the bounding box and whether Bevy's culling keeps it.
//!
//! It runs with `LM24_DIAG=1`: a Bevy `App` without a window that builds the race scene, advances
//! the simulation a few seconds and prints the report at some frames, once in `Update` and once in
//! `PostUpdate` (after Bevy's culling, which is what the card receives).

use bevy::camera::primitives::{Aabb, Frustum, MeshAabb, Sphere};
use bevy::camera::visibility::{
    NoCpuCulling, NoFrustumCulling, VisibilityRange, VisibilitySystems,
};
use bevy::math::Affine3A;
use bevy::prelude::*;
use lm24_core::fixed_timestep::{SIM_HZ, SIM_STEP};

use crate::{
    car_follows_simulation, identify_drawn_cars, mount_scene, DrawnCarOf,
    Game, View,
};

/// The centre of a mesh (the average of the vertices, in `E` in world space).
fn vertex_center(mesh: &Mesh) -> Option<Vec3> {
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        return None;
    };
    if v.is_empty() {
        return None;
    }
    let mut s = Vec3::ZERO;
    for p in v {
        s += Vec3::from(*p);
    }
    Some(s / v.len() as f32)
}

/// The `Aabb` of the MESH: the same function that Bevy's `calculate_bounds` uses
/// (`MeshAabb::get_aabb`).
fn mesh_box(mesh: &Mesh) -> Option<(Vec3, Vec3)> {
    let a = mesh.get_aabb()?;
    Some((Vec3::from(a.min()), Vec3::from(a.max())))
}

/// The verdict about the box: is the box used by Bevy's culling on top of the car?
pub fn box_verdict(box_in_world: Vec3, car: Vec3) -> (f32, &'static str) {
    let d = (box_in_world - car).length();
    if d <= 0.25 {
        (d, "THE BOX IS ON THE CAR")
    } else if box_in_world.length() <= 0.5 {
        (d, "THE BOX FELL AT (0,0,0)")
    } else {
        (d, "THE BOX IS FAR FROM THE CAR")
    }
}

/// An entity of the drawn car, with everything Bevy's culling looks at.
#[derive(Debug, Clone)]
pub struct Line {
    /// The id of the entity.
    pub entity: String,
    /// The `Transform.translation` written by `lm24-app` (the displacement of the mesh).
    pub transform: Vec3,
    /// The `GlobalTransform.translation` (the one Bevy draws).
    pub global: Vec3,
    /// The local `Aabb` (the mesh one, stored by Bevy).
    pub location_box: Option<(Vec3, Vec3)>,
    /// The box in world space: what `check_visibility_cpu_culling` tests (`GlobalTransform ×
    /// Aabb`).
    pub box_in_world: Option<(Vec3, Vec3)>,
    /// Bevy's predicate (`Frustum::intersects_obb`), with the same arguments.
    pub frustum_obb: Option<bool>,
    /// The sphere pre-test (the same system, before the OBB).
    pub frustum_sphere: Option<bool>,
    /// `ViewVisibility` (what Bevy decided).
    pub visible: bool,
    /// `InheritedVisibility` (what the propagation gave).
    pub heir: bool,
    /// The raw `Visibility` (what the entity asks for).
    pub visibility: String,
    /// The `RenderLayers` (the view mask has to cross it).
    pub layers: String,
    /// Has `NoFrustumCulling`?
    pub without_cull: bool,
    /// Has `NoCpuCulling`? (leaves the culling to the GPU)
    pub without_cull_cpu: bool,
    /// Has `VisibilityRange`? (a LOD by distance, which also culls)
    pub has_range: bool,
    /// Has a `ChildOf`? (the `GlobalTransform` could come from a parent)
    pub has_parent: bool,
    /// Has `MeshMaterial3d`?
    pub has_material: bool,
    /// The mesh box (the same that `calculate_bounds` puts in the `Aabb`).
    pub mesh: Option<(Vec3, Vec3)>,
    /// The centre (average of the vertices) of the mesh, in `E`.
    pub mesh_center: Option<Vec3>,
    /// The car position in world space (from the physics), in `E`.
    pub from_car: [f32; 3],
}

impl Line {
    /// The line of an entity (text, for the log).
    pub fn text(&self) -> String {
        let (cx, halves, world) = match (&self.location_box, &self.box_in_world) {
            (Some((mn, mx)), Some((wmn, wmx))) => (
                format!("{:.3?}..{:.3?}", mn, mx),
                format!("{:.3?}", (mx - mn) * 0.5),
                format!("{:.3?}..{:.3?}", wmn, wmx),
            ),
            _ => ("NO Aabb".to_string(), "-".to_string(), "-".to_string()),
        };
        let (dist, verdict) = match &self.box_in_world {
            Some((mn, mx)) => {
                let car = Vec3::from(self.from_car);
                if self.from_car == [0.0; 3] {
                    (f32::NAN, "NO CAR")
                } else {
                    box_verdict((mn + mx) * 0.5, car)
                }
            }
            None => (f32::NAN, "NO BOX"),
        };
        format!(
            "    {}\n      T {:+.4?} | G {:+.4?} | delta(T->G) {:.6} | ViewVisibility {} | InheritedVisibility {} | Visibility {} | layers {}\n\x20     local Aabb centre {} half {} | WORLD Aabb {} | frustum: obb {} sphere {} | box at {:.4} E from the car -> {}\n\x20     mesh (from calculate_bounds) {} centre {:.3?} | from the car {:.3?} | NoFrustumCulling {} NoCpuCulling {} VisibilityRange {} ChildOf {} | Mesh3d true MeshMaterial3d {} DrawnCar true DrawnCarOf true",
            self.entity,
            self.transform,
            self.global,
            (self.global - self.transform).length(),
            self.visible,
            self.heir,
            self.visibility,
            self.layers,
            cx,
            halves,
            world,
            self.frustum_obb
                .map(|v| v.to_string())
                .unwrap_or_else(|| "no Aabb".into()),
            self.frustum_sphere
                .map(|v| v.to_string())
                .unwrap_or_else(|| "no Aabb".into()),
            dist,
            verdict,
            self.mesh
                .map(|(mn, mx)| format!("{:.3?}..{:.3?}", mn, mx))
                .unwrap_or_else(|| "NO POSITIONS".into()),
            self.mesh_center.unwrap_or(Vec3::NAN),
            self.from_car,
            self.without_cull,
            self.without_cull_cpu,
            self.has_range,
            self.has_parent,
            self.has_material,
        )
    }
}

/// Everything this module prints in one pass (per car).
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Which car it is (0 = player, k = `ai[k − 1]`).
    pub car: usize,
    /// The entities of that car.
    pub lines: Vec<Line>,
    /// How many of those entities Bevy considers visible.
    pub visible: usize,
    /// How many would pass Bevy's predicate (`intersects_obb`).
    pub no_frustum: usize,
    /// How many have an `Aabb`.
    pub with_box: usize,
    /// The car position (from the physics).
    pub position: [f32; 3],
}

impl Report {
    /// The line per car (the summary).
    pub fn summary(&self, player: bool, detailed: bool) -> String {
        let t = self
            .lines
            .first()
            .map(|l| l.transform)
            .unwrap_or(Vec3::ZERO);
        let g = self.lines.first().map(|l| l.global).unwrap_or(Vec3::ZERO);
        let (dist, verdict) = self
            .lines
            .first()
            .and_then(|l| l.box_in_world)
            .map(|(mn, mx)| box_verdict((mn + mx) * 0.5, Vec3::from(self.position)))
            .unwrap_or((f32::NAN, "NO BOX"));
        let mut s = format!(
            "car {} ({}): {} entity(ies) | Transform.translation {:?} | GlobalTransform.translation {:?} | delta(T->G) {:.6} | visible {}/{} | inside the frustum (obb) {}/{} | with Aabb {}/{} | box at {:.4} E from the car ({})",
            self.car,
            if player { "player" } else { "IA" },
            self.lines.len(),
            t,
            g,
            (g - t).length(),
            self.visible,
            self.lines.len(),
            self.no_frustum,
            self.lines.len(),
            self.with_box,
            self.lines.len(),
            dist,
            verdict,
        );
        if detailed {
            for l in &self.lines {
                s.push('\n');
                s.push_str(&l.text());
            }
        }
        s
    }
}

/// The environment of a pass (what is not per car): the camera, the view and the race.
pub struct Context {
    /// The schedule in which this report was read (`Update`, `PostUpdate`).
    pub spot: &'static str,
    /// The frame of the tool (the system counter).
    pub frame: u32,
    /// How many physics steps have run (the simulated time).
    pub steps: u64,
    /// The `focus`/`dist` of the view.
    pub focus: Vec3,
    /// The distance from the camera to the focus.
    pub dist: f32,
    /// The radius of the pack used by the camera for the framing.
    pub pack_radius: f32,
    /// The centre of the box of the pack (the focus should be this).
    pub pack_center: [f32; 3],
    /// The camera position (the `GlobalTransform` Bevy uses in the culling).
    pub camera: Vec3,
    /// The direction the camera looks at.
    pub camera_direction: Vec3,
    /// `near`/`far`/`fov` of the projection.
    pub near: f32,
    /// `far`.
    pub far: f32,
    /// The vertical FOV (radians).
    pub fov_rad: f32,
    /// How many entities with `DrawnCar` + `Mesh3d` there are.
    pub car_entities: usize,
    /// How many of those have no `DrawnCarOf`.
    pub without_index: usize,
    /// Is the camera active? (an inactive camera culls nothing)
    pub active_camera: bool,
}

impl Context {
    /// The header of a pass (the summary of the environment).
    pub fn text(&self) -> String {
        format!(
            "\n== drawing [{}] frame {}: steps {} ({:.2} s simulated) | camera at {:.3} E from the focus {:?} (pack radius {:.3} E, centre {:?}) | camera at {:?} looking at {:?} (active {}) | near {:.4} far {:.0} fov {:.1} deg (half FOV {:.1}) | {} car entity(ies) ({} without index) ==",
            self.spot,
            self.frame,
            self.steps,
            self.steps as f32 * SIM_STEP,
            self.dist,
            self.focus,
            self.pack_radius,
            self.pack_center,
            self.camera,
            self.camera_direction,
            self.active_camera,
            self.near,
            self.far,
            self.fov_rad.to_degrees(),
            self.fov_rad.to_degrees() * 0.5,
            self.car_entities,
            self.without_index,
        )
    }
}

/// A car and its entities, read by Bevy.
#[allow(clippy::type_complexity)]
type CarsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static DrawnCarOf,
        &'static Transform,
        &'static GlobalTransform,
        &'static Mesh3d,
        &'static ViewVisibility,
        &'static InheritedVisibility,
        &'static Visibility,
        Option<&'static Aabb>,
        Option<&'static bevy::camera::visibility::RenderLayers>,
        Has<NoFrustumCulling>,
        Has<NoCpuCulling>,
        Has<VisibilityRange>,
        Has<ChildOf>,
        Has<MeshMaterial3d<StandardMaterial>>,
    ),
    With<lm24_render_bevy::DrawnCar>,
>;

/// Collects the lines per car (the same function for `Update` and `PostUpdate`).
#[allow(clippy::too_many_arguments)]
fn gather(
    cars: &CarsQuery,
    meshes: &Assets<Mesh>,
    frustum: Option<&Frustum>,
    positions: &[[f32; 3]],
    how_many: usize,
) -> Vec<Report> {
    let mut reports: Vec<Report> = (0..how_many)
        .map(|i| Report {
            car: i,
            position: positions.get(i).copied().unwrap_or([0.0; 3]),
            ..Report::default()
        })
        .collect();
    for (
        e,
        from,
        t,
        g,
        mesh,
        vis,
        heir,
        visibility,
        aabb,
        layers,
        without_cull,
        without_cpu,
        range,
        parent,
        material,
    ) in cars.iter()
    {
        let Some(r) = reports.get_mut(from.0) else {
            continue;
        };
        let mesh_box = meshes.get(&mesh.0).and_then(mesh_box);
        let mesh_center = meshes.get(&mesh.0).and_then(vertex_center);
        let affine = g.affine();
        let (box_in_world, obb, sphere) = match aabb {
            Some(a) => {
                let obb = frustum.map(|f| f.intersects_obb(a, &affine, true, false));
                let sphere = frustum.map(|f| {
                    f.intersects_sphere(
                        &Sphere {
                            center: affine.transform_point3a(a.center),
                            radius: g.radius_vec3a(a.half_extents),
                        },
                        false,
                    )
                });
                let (wmn, wmx) = corners_in_world(a, &affine);
                (Some((wmn, wmx)), obb, sphere)
            }
            None => (None, None, None),
        };
        if aabb.is_some() {
            r.with_box += 1;
        }
        if vis.get() {
            r.visible += 1;
        }
        if obb == Some(true) {
            r.no_frustum += 1;
        }
        r.lines.push(Line {
            entity: format!("{e}"),
            transform: t.translation,
            global: g.translation(),
            location_box: aabb.map(|a| (Vec3::from(a.min()), Vec3::from(a.max()))),
            box_in_world,
            frustum_obb: obb,
            frustum_sphere: sphere,
            visible: vis.get(),
            heir: heir.get(),
            visibility: format!("{visibility:?}"),
            layers: layers
                .map(|c| format!("{c:?}"))
                .unwrap_or_else(|| "default".into()),
            without_cull,
            without_cull_cpu: without_cpu,
            has_range: range,
            has_parent: parent,
            has_material: material,
            mesh: mesh_box,
            mesh_center,
            from_car: r.position,
        });
    }
    reports
}

/// The world box of an `Aabb`: the 8 transformed corners.
fn corners_in_world(a: &Aabb, affine: &Affine3A) -> (Vec3, Vec3) {
    let mn = a.min();
    let mx = a.max();
    let mut wmn = Vec3::splat(f32::INFINITY);
    let mut wmx = Vec3::splat(f32::NEG_INFINITY);
    for i in 0..8 {
        let p = Vec3::new(
            if i & 1 == 0 { mn.x } else { mx.x },
            if i & 2 == 0 { mn.y } else { mx.y },
            if i & 4 == 0 { mn.z } else { mx.z },
        );
        let w = affine.transform_point3(p);
        wmn = wmn.min(w);
        wmx = wmx.max(w);
    }
    (wmn, wmx)
}

/// The environment (the camera + the view + the race), read the same way in both schedules.
#[allow(clippy::type_complexity)]
fn context(
    spot: &'static str,
    frame: u32,
    race: &crate::race::Race,
    view: &View,
    camera: &Query<(&GlobalTransform, &Frustum, &Projection, &Camera), lm24_render_bevy::MainCamera>,
    total: usize,
    without_index: usize,
) -> Context {
    let (cam_pos, cam_dir, near, far, fov, active) = camera
        .iter()
        .next()
        .map(|(g, _, p, c)| {
            let pos = g.translation();
            let dir = g.forward().as_vec3();
            match p {
                Projection::Perspective(pp) => (pos, dir, pp.near, pp.far, pp.fov, c.is_active),
                _ => (pos, dir, 0.0, 0.0, 0.0, c.is_active),
            }
        })
        .unwrap_or((Vec3::ZERO, Vec3::Z, 0.0, 0.0, 0.0, false));
    Context {
        spot,
        frame,
        steps: race.steps,
        focus: view.focus,
        dist: view.dist,
        pack_radius: race.pack_radius(),
        pack_center: race.pack_center(),
        camera: cam_pos,
        camera_direction: cam_dir,
        near,
        far,
        fov_rad: fov,
        car_entities: total,
        without_index,
        active_camera: active,
    }
}

/// The text of a pass (header + summary per car + the list per entity of cars 0 and 1).
pub fn report_text(ctx: &Context, reports: &[Report], detailed: bool) -> String {
    let mut s = ctx.text();
    for r in reports {
        // The list PER ENTITY only for the first two cars (the player and the 1st AI).
        s.push('\n');
        s.push_str(&r.summary(r.car == 0, detailed && r.car <= 1));
    }
    s
}

// The systems.

/// The drawing report in `Update` (the old value: the `PostUpdate` of the previous frame).
#[allow(clippy::type_complexity)]
pub fn log_drawing(
    mut frames: Local<u32>,
    race: Option<Res<crate::Race>>,
    view: Res<View>,
    meshes: Res<Assets<Mesh>>,
    cars: CarsQuery,
    camera: Query<(&GlobalTransform, &Frustum, &Projection, &Camera), lm24_render_bevy::MainCamera>,
    without_index: Query<
        Entity,
        (
            With<lm24_render_bevy::DrawnCar>,
            With<Mesh3d>,
            Without<DrawnCarOf>,
        ),
    >,
) {
    *frames += 1;
    if !matches!(*frames, 3 | 180) {
        return;
    }
    let Some(race) = &race else {
        return;
    };
    let how_many = 1 + race.0.ai.len();
    let positions = race.0.current_positions();
    let frustum = camera.iter().next().map(|(_, f, _, _)| f);
    let reports = gather(&cars, &meshes, frustum, &positions, how_many);
    let ctx = context(
        "Update",
        *frames,
        &race.0,
        &view,
        &camera,
        cars.iter().count(),
        without_index.iter().count(),
    );
    println!("{}", report_text(&ctx, &reports, true));
}

/// The drawing report in `PostUpdate`, AFTER Bevy's culling: the value of the frame.
#[allow(clippy::type_complexity)]
pub fn log_drawing_in_post_update(
    mut frames: Local<u32>,
    race: Option<Res<crate::Race>>,
    view: Res<View>,
    meshes: Res<Assets<Mesh>>,
    cars: CarsQuery,
    camera: Query<(&GlobalTransform, &Frustum, &Projection, &Camera), lm24_render_bevy::MainCamera>,
    without_index: Query<
        Entity,
        (
            With<lm24_render_bevy::DrawnCar>,
            With<Mesh3d>,
            Without<DrawnCarOf>,
        ),
    >,
) {
    *frames += 1;
    if !matches!(*frames, 3 | 180 | 1 | 2) {
        return;
    }
    let Some(race) = &race else {
        return;
    };
    let how_many = 1 + race.0.ai.len();
    let positions = race.0.current_positions();
    let frustum = camera.iter().next().map(|(_, f, _, _)| f);
    let reports = gather(&cars, &meshes, frustum, &positions, how_many);
    let ctx = context(
        "PostUpdate",
        *frames,
        &race.0,
        &view,
        &camera,
        cars.iter().count(),
        without_index.iter().count(),
    );
    // In the first passes the detail per entity is the most useful; at frame 180 only the summary.
    println!("{}", report_text(&ctx, &reports, *frames <= 3));
}

// The `LM24_DIAG` run.

/// Advances the simulation ~`LM24_DIAG_SECONDS` s (default `5`) in the 1st frame.
fn advance_simulation(race: Option<ResMut<crate::Race>>, mut done: Local<bool>) {
    if *done {
        return;
    }
    let Some(mut race) = race else {
        return;
    };
    *done = true;
    let seconds: f32 = std::env::var("LM24_DIAG_SECONDS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(5.0);
    let target = (seconds.max(0.0) * SIM_HZ as f32).round() as u64;
    let mut guards = 0u64;
    while race.0.steps < target && guards < target * 3 + 100 {
        race.0.one_step();
        guards += 1;
    }
    println!(
        "diag: advanced the simulation to {} steps ({:.2} s of simulated time)",
        race.0.steps,
        race.0.steps as f32 * SIM_STEP
    );
}

/// Runs the diagnosis (`LM24_DIAG=1`): the app's scene in a Bevy `App` without a window, with both
/// reports.
pub fn run() -> i32 {
    let runtime = lm24_engine::runtime::Runtime::boot();
    if !runtime.installed {
        eprintln!(
            "warning: no installation found in {}. Set LM24_GAME_DIR.",
            runtime.root.display()
        );
    }
    let video = lm24_engine::video::ConfigVideo::from_original();

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.build().set(WindowPlugin {
        primary_window: None,
        exit_condition: bevy::window::ExitCondition::DontExit,
        ..default()
    }));
    app.insert_resource(Game { runtime, video });
    app.add_plugins(lm24_render_bevy::PluginSceneRender);
    app.add_systems(Startup, mount_scene);
    app.add_systems(
        Update,
        (
            advance_simulation,
            identify_drawn_cars,
            car_follows_simulation,
            crate::apply_camera,
            log_drawing,
            print_and_exits,
        )
            .chain(),
    );
    app.add_systems(
        PostUpdate,
        log_drawing_in_post_update.after(VisibilitySystems::CheckVisibility),
    );
    app.run();
    0
}

/// The system that exits after a few frames (`LM24_DIAG` is one pass, not a session).
fn print_and_exits(mut frames: Local<u32>, mut output: MessageWriter<AppExit>) {
    *frames += 1;
    let last: u32 = std::env::var("LM24_DIAG_FRAMES")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(10);
    if *frames >= last {
        output.write(AppExit::Success);
    }
}

// Tests (without a window).

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::render::mesh::PrimitiveTopology as Topology;

    #[test]
    fn cull_box_this_in_car_is_not_in_origin() {
        let mesh_in = |p: Vec3| {
            let mut m = Mesh::new(Topology::TriangleList, RenderAssetUsages::default());
            let v: Vec<[f32; 3]> = [
                p + Vec3::new(-0.04, -0.02, -0.09),
                p + Vec3::new(0.04, 0.02, -0.09),
                p + Vec3::new(0.0, 0.02, 0.09),
                p + Vec3::new(0.0, -0.02, 0.09),
            ]
            .iter()
            .map(|q| q.to_array())
            .collect();
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, v);
            m
        };
        let player = Vec3::new(40.210938, -3.4484863, 24.454346);
        let ai = Vec3::new(40.218975, -3.4484863, 25.104296);
        for p in [player, ai] {
            let m = mesh_in(p);
            let (mn, mx) = mesh_box(&m).expect("the mesh has positions");
            let center = (mn + mx) * 0.5;
            let (d, verdict) = box_verdict(center, p);
            assert!(
                d < 1e-5,
                "the mesh box must be on top of the car {p:?}: centre {center:?} (d {d})"
            );
            assert_eq!(verdict, "THE BOX IS ON THE CAR");
            assert!(
                center.length() > 10.0,
                "the box must NOT fall at (0,0,0): centre {center:?}"
            );
        }
        let (_, v) = box_verdict(Vec3::ZERO, player);
        assert_eq!(v, "THE BOX FELL AT (0,0,0)");
        let (_, v) = box_verdict(Vec3::new(10.0, 0.0, 0.0), player);
        assert_eq!(v, "THE BOX IS FAR FROM THE CAR");
    }

    #[test]
    fn box_in_world_follows_global() {
        let aabb = Aabb::from_min_max(Vec3::new(-1.0, -2.0, -3.0), Vec3::new(1.0, 2.0, 3.0));
        let identity = Affine3A::IDENTITY;
        let (mn, mx) = corners_in_world(&aabb, &identity);
        assert!((mn - Vec3::new(-1.0, -2.0, -3.0)).length() < 1e-6, "{mn:?}");
        assert!((mx - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-6, "{mx:?}");
        let t = Affine3A::from_translation(Vec3::new(100.0, 0.0, -50.0));
        let (mn, mx) = corners_in_world(&aabb, &t);
        assert!(
            (mn - Vec3::new(99.0, -2.0, -53.0)).length() < 1e-6,
            "{mn:?}"
        );
        assert!(
            (mx - Vec3::new(101.0, 2.0, -47.0)).length() < 1e-6,
            "{mx:?}"
        );
    }

    #[test]
    fn summary_per_car_brings_box_and_counts() {
        let car = Vec3::new(40.0, -3.4, 24.5);
        let line = Line {
            entity: "2v1".into(),
            transform: Vec3::ZERO,
            global: Vec3::ZERO,
            location_box: Some((car - Vec3::splat(0.05), car + Vec3::splat(0.05))),
            box_in_world: Some((car - Vec3::splat(0.05), car + Vec3::splat(0.05))),
            frustum_obb: Some(true),
            frustum_sphere: Some(true),
            visible: true,
            heir: true,
            visibility: "Inherited".into(),
            layers: "0".into(),
            without_cull: false,
            without_cull_cpu: false,
            has_range: false,
            has_parent: false,
            has_material: true,
            mesh: None,
            mesh_center: Some(car),
            from_car: car.to_array(),
        };
        let report = Report {
            car: 0,
            lines: vec![line; 16],
            visible: 16,
            no_frustum: 16,
            with_box: 16,
            position: car.to_array(),
        };
        let text = report.summary(true, true);
        assert!(text.contains("player"), "{text}");
        assert!(text.contains("visible 16/16"), "{text}");
        assert!(text.contains("inside the frustum (obb) 16/16"), "{text}");
        assert!(text.contains("THE BOX IS ON THE CAR"), "{text}");
        assert!(text.contains("ViewVisibility true"), "{text}");
        assert_eq!(text.matches("ViewVisibility true").count(), 16, "{text}");
    }
}
