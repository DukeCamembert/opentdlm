//! The light of the car bodies in each frame (`SetupObjectRender` `0x45df90` and `CarRegionFlags`
//! `0x459a20`).
//!
//! - The original recomputes the colour table `+0xc0` of each object in every frame, with the
//!   current car matrix.
//! - `CarRegionFlags` sets in `obj+0xd8` the bits of the regions the car is in; under a bridge or
//!   in
//!   the pits the light is lower.
//! - `FUN_00413540` adds the headlight of another car.

use bevy::prelude::*;
use lm24_engine::car::{
    wheel_face_color, object_light_by_regions, object_light_by_headlight, drawing_sun, Car,
    LightQ12, MatrixQ12, InWorld, CAR_BASE,
};
use lm24_render_bevy::{vertex_color, BodyColor};

/// The first region walked by `CarRegionFlags` and the last, exclusive (`0xd..0x13`).
const REGIONS: std::ops::Range<usize> = 0x0d..0x13;

/// What is needed to relight the cars: the model, the light and the direction of the scene.
#[derive(Resource)]
pub struct CarsLight {
    pub car: Car,
    /// The model of each opponent (`i − 1`). Without an entry, the player's.
    pub from_ai: Vec<Car>,
    pub light: LightQ12,
    /// The physical direction of the sun (`base[0]` is its `drawing_sun`).
    pub direction: [i32; 3],
    /// The ambient of the body: `0x40`, plus `0x6fd79c >> 1` with a time scale > 0 (the 24 Hours).
    pub base: i32,
    /// Per car, the face colour of the even and odd wheels (`FUN_0045f850`), from the same
    /// calculation.
    pub wheels: Vec<[[u8; 3]; 2]>,
    /// Per car: the region bits, the matrix and the headlight of the last calculation (only
    /// rewritten when they change).
    last: Vec<Option<(u32, [i16; 9], HeadlightInObject)>>,
    logged: bool,
    /// The [`crate::drawing_bevy::FrameDrawing::drawings`] of the last pass.
    seen_drawing: u64,
}

impl CarsLight {
    pub fn new(car: Car, light: LightQ12, direction: [i32; 3]) -> Self {
        Self {
            car,
            from_ai: Vec::new(),
            light,
            direction,
            base: CAR_BASE,
            wheels: Vec::new(),
            last: Vec::new(),
            logged: false,
            seen_drawing: 0,
        }
    }
}

/// `CarRegionFlags`: the bits `1 << i` of the regions `0xd..0x13` with a box that contains `(x,
/// z)`.
pub fn region_bits(regions: &[Vec<lm24_data::trk_nodes::Box>], pos_u: [i32; 3]) -> u32 {
    let mut bits = 0;
    for i in REGIONS {
        let inside = regions.get(i).is_some_and(|cs| {
            cs.iter().any(|c| {
                c.xmin <= pos_u[0] && pos_u[0] <= c.xmax && c.zmin <= pos_u[2] && pos_u[2] <= c.zmax
            })
        });
        if inside {
            bits |= 1 << i;
        }
    }
    bits
}

/// What `FUN_00413540` returns to an object: `l` and the matrix of the car whose headlight lights
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadlightInObject {
    pub l: i32,
    pub orient: Option<[i16; 9]>,
}

impl HeadlightInObject {
    /// Without any headlight: `l` = `0x6fd404` (`0xff` by day).
    #[cfg(test)]
    pub const FROM_DAY: Self = Self { l: 0xff, orient: None };
}

/// A car for `FUN_00413540`: the position in u (`obj+0x20..28` = `pos >> 6`), the matrix `obj+0xc`
/// and the headlight state.
#[derive(Clone, Copy)]
pub struct CarThatLights {
    pub pos_u: [i32; 3],
    pub orient: [i16; 9],
    pub lit: bool,
}

/// `FUN_00413540`: walks the cars in the order of table `DAT_004bd410`, skips itself and keeps the
/// strongest headlight.
pub fn headlight_more_strong(target: usize, cars: &[CarThatLights], fd404: i32) -> HeadlightInObject {
    let Some(own) = cars.get(target) else {
        return HeadlightInObject { l: fd404, orient: None };
    };
    let mut best: Option<(i32, [i16; 9])> = None;
    for (j, c) in cars.iter().enumerate() {
        if j == target || !c.lit {
            continue;
        }
        let v = crate::headlight_light::headlight_in_point(own.pos_u, c.pos_u, &c.orient);
        if v > best.map_or(0, |m| m.0) {
            best = Some((v, c.orient));
        }
    }
    match best {
        Some((v, o)) => HeadlightInObject { l: (v + fd404).min(0xff), orient: Some(o) },
        None => HeadlightInObject { l: fd404, orient: None },
    }
}

/// The colour table of a car in the pose `in_world` with the region bits `bits`, by day and without
/// headlights.
#[cfg(test)]
pub fn car_table(l: &CarsLight, in_world: &InWorld, bits: u32) -> Vec<[u8; 3]> {
    car_table_of(l, 0, in_world, bits, HeadlightInObject::FROM_DAY).0
}

/// The colour table of car `i` (`0` = the player) with its own model, and the colour of its wheels.
pub fn car_table_of(
    l: &CarsLight,
    i: usize,
    in_world: &InWorld,
    bits: u32,
    headlight: HeadlightInObject,
) -> (Vec<[u8; 3]>, [[u8; 3]; 2]) {
    let (light, line_2) = object_light_by_headlight(l.light, headlight.l, headlight.orient.as_ref());
    let (light, base, _) = object_light_by_regions(bits, light, drawing_sun(l.direction), 0);
    let mut m: MatrixQ12 = Car::matrix_to_sun(in_world, base);
    // Row 2 of the scene base is zero in the normal path (`Car::matrix_to_sun`).
    if let Some(d) = line_2 {
        m[2] = Car::base_line(in_world, d);
    }
    let car = i.checked_sub(1).and_then(|k| l.from_ai.get(k)).unwrap_or(&l.car);
    let wheels = [0, 1].map(|k| wheel_face_color(k, &m, &light, l.base));
    (car.color_table_with_base(&m, &light, l.base), wheels)
}

/// Relights the body of each car: the colour table with the current matrix and the regions.
pub fn relight_cars(
    light: Option<ResMut<CarsLight>>,
    race: Option<Res<crate::Race>>,
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    bodies: Query<(&BodyColor, &Mesh3d)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
) {
    let (Some(mut l), Some(race), Some(mut meshes)) = (light, race, meshes) else {
        return;
    };
    let c = &race.0;
    let regions = c
        .path
        .node_track
        .as_ref()
        .map(|p| p.regions.as_slice())
        .unwrap_or(&[]);
    let n = 1 + c.ai.len();
    if l.last.len() != n {
        l.last = vec![None; n];
        l.wheels = vec![[[0; 3]; 2]; n];
    }
    // The scene light is the one left by the clock in this frame (the sun `0x6fd8f8..` and the base
    // `0x6fd90a..`).
    if let Some((sky, sun, _, _)) = drawing
        .as_ref()
        .and_then(|d| crate::track_light::clock_key(&d.frame_link.clock))
    {
        let (light, direction) = (
            lm24_engine::render::clock_light(sky),
            lm24_engine::render::clock_direction(sun),
        );
        let clock = drawing.as_ref().map(|d| &d.frame_link.clock);
        let light_half = clock
            .filter(|r| r.scale > 0)
            .map_or(0, |r| i32::from(r.dark) >> 1);
        let base = CAR_BASE + light_half;
        if (light, direction, base) != (l.light, l.direction, l.base) {
            l.light = light;
            l.direction = direction;
            l.base = base;
            l.last.iter_mut().for_each(|u| *u = None);
        }
    }
    // `FUN_00413540`: the cars in the order of table `DAT_004bd410` and `0x6fd404`.
    let fd404 = drawing
        .as_ref()
        .and_then(|d| crate::headlight_light::night_light(d.frame_link.clock.dark))
        .unwrap_or(0xff);
    let by_table: Vec<usize> = (0..n).filter_map(|k| c.table_car(k)).collect();
    let that_light: Vec<CarThatLights> = by_table
        .iter()
        .map(|&i| {
            let car = if i == 0 { &c.player.car } else { &c.ai[i - 1].car };
            CarThatLights {
                pos_u: car.pos.map(|v| v >> 6),
                orient: car.orient,
                lit: drawing
                    .as_ref()
                    .and_then(|d| d.headlights.get(i))
                    .is_some_and(|f| f.on),
            }
        })
        .collect();
    // The cars the object loop lit in this frame's drawing (`None` = no new drawing, e.g. the name
    // screen: all are relit). The loop (`RaceRender` `0x458b66..0x458ca6`) runs `SetupObjectRender`
    // when the object's `+0x44` stamp is older than `0x6fe17c` or, only at LOD 0, on the camera car
    // and 1 frame in 4 on the others; a far car keeps its last colour until the clock light changes.
    let light_cars = drawing
        .as_ref()
        .filter(|d| d.drawings != l.seen_drawing)
        .map(|d| d.last.light_cars.clone());
    if let Some(d) = drawing.as_ref() {
        l.seen_drawing = d.drawings;
    }
    let mut tables: Vec<Option<Vec<[u8; 3]>>> = vec![None; n];
    for (i, t) in tables.iter_mut().enumerate() {
        if drawing.as_ref().is_some_and(|d| i != 0 && d.not_if_draws(i)) {
            continue;
        }
        if light_cars.as_ref().is_some_and(|v| !v.contains(&i)) {
            continue;
        }
        let (car, in_world) = if i == 0 {
            (&c.player.car, c.player.in_world())
        } else {
            (&c.ai[i - 1].car, c.ai[i - 1].in_world())
        };
        let bits = region_bits(regions, car.pos.map(|v| v >> 6));
        let headlight = match by_table.iter().position(|&k| k == i) {
            Some(k) => headlight_more_strong(k, &that_light, fd404),
            None => HeadlightInObject { l: fd404, orient: None },
        };
        let key = (bits, car.orient, headlight);
        if l.last[i] == Some(key) {
            continue;
        }
        if i == 0 && (l.last[0].map(|u| u.0) != Some(bits) || !l.logged) {
            println!("car light: regions {bits:#x} (0x2000/0x8000 = under a bridge)");
            l.logged = true;
        }
        l.last[i] = Some(key);
        let (table, wheels) = car_table_of(&l, i, &in_world, bits, headlight);
        l.wheels[i] = wheels;
        *t = Some(table);
    }
    if tables.iter().all(Option::is_none) {
        return;
    }
    let color = |t: &[[u8; 3]], i: u16| t.get(i as usize).copied().unwrap_or([0, 0, 0]);
    for (cc, mesh) in &bodies {
        let Some(Some(t)) = tables.get(cc.car) else {
            continue;
        };
        if let Some(mut m) = meshes.get_mut(&mesh.0) {
            let colors: Vec<[f32; 4]> = cc
                .indices
                .iter()
                .map(|&i| vertex_color(color(t, i)))
                .collect();
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::trk_nodes::Box;

    #[test]
    fn footbridge_regions_give_ce_bits() {
        let mut regions: Vec<Vec<Box>> = vec![Vec::new(); 33];
        regions[13].push(Box::from_fields([-262712, -261433, -37403, -35983]));
        regions[15].push(Box::from_fields([-261859, -259871, -36125, -35415]));
        regions[16].push(Box::from_fields([0, 10, 0, 10]));
        assert_eq!(region_bits(&regions, [-261762, 1373, -36009]), 0xa000);
        assert_eq!(region_bits(&regions, [0, 0, 0]), 0x10000);
        assert_eq!(region_bits(&regions, [100, 0, 100]), 0);
    }

    #[test]
    fn in_ce_track02_point_this_under_footbridge() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            println!("[skip] no game installation");
            return;
        };
        let c = crate::race::Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let regions = &c
            .path
            .node_track
            .as_ref()
            .expect(".trk nodes")
            .regions;
        assert_eq!(region_bits(regions, [-261762, 1373, -36009]), 0xa000);
        let grid = c.player.car.pos.map(|v| v >> 6);
        println!("on the grid: {:#x}", region_bits(regions, grid));
    }

    #[test]
    fn headlight_more_strong_of_other_cars() {
        const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        let c = |z: i32, lit| CarThatLights { pos_u: [0, 0, z], orient: ID, lit };
        let cars = [c(0, true), c(-90 * 128, true), c(-90 * 128, true), c(-200 * 128, true)];
        let f = headlight_more_strong(0, &cars, 16);
        assert_eq!(f, HeadlightInObject { l: 0xff, orient: Some(ID) });
        let only = [c(0, true)];
        assert_eq!(headlight_more_strong(0, &only, 16), HeadlightInObject { l: 16, orient: None });
        let off = [c(0, false), c(-90 * 128, false)];
        assert_eq!(headlight_more_strong(0, &off, 16), HeadlightInObject { l: 16, orient: None });
        let far = [c(0, false), c(-110 * 128, true)];
        assert_eq!(headlight_more_strong(0, &far, 16).l, 247);
    }

    #[test]
    fn under_footbridge_car_darkens() {
        let root = lm24_core::game_dir::root();
        let Ok(car) = Car::from_install(&root, "LMCAR02") else {
            println!("[skip] no game installation");
            return;
        };
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let (light, direction) = lm24_engine::render::light_is_object_direction(&world, 0);
        let l = CarsLight::new(car.clone(), light, direction);
        let in_world = InWorld::standing([0.0; 3]);
        let outside = car_table(&l, &in_world, 0);
        let mount = car.color_table(
            &Car::matrix_to_sun(&in_world, drawing_sun(direction)),
            &object_light_by_headlight(light, 0xff, None).0,
        );
        assert_eq!(outside, mount, "without a region it is the table of the loading with 413540");
        let under = car_table(&l, &in_world, 0xa000);
        let sum = |t: &[[u8; 3]]| {
            t.iter()
                .map(|c| c.iter().map(|&v| v as u64).sum::<u64>())
                .sum::<u64>()
        };
        println!(
            "colour sum: outside {} under {}",
            sum(&outside),
            sum(&under)
        );
        assert!(sum(&under) < sum(&outside));
    }
}
