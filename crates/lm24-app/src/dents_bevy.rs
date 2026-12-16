//! The damage deformation in the window (`FUN_00479c30` + `ProjectModelVertices` `0x458188`).
//!
//! The original keeps, per model vertex, an offset (`model+0xf4`) that `ProjectModelVertices` adds
//! to `x` and `z` before projecting. Here the body mesh is baked in world space; each mesh carries
//! [`BodyVertices`] (the model vertex of each vertex and the world vector of a step of 1 in
//! `x`/`z`), and the positions are rebuilt when the damage zones change.

use std::collections::HashMap;

use bevy::prelude::*;
use lm24_data::body_damage::{displacements, vertex_groups, VertexGroups, ZONES};
use lm24_render_bevy::BodyVertices;

/// The groups of each car and, per mesh, the source positions and the zones last used.
#[derive(Default)]
pub struct DentedState {
    groups: HashMap<usize, (VertexGroups, usize)>,
    meshes: HashMap<Entity, (Vec<[f32; 3]>, [i32; ZONES])>,
    logged: bool,
    counted: bool,
}

/// `LM24_DAMAGE_TEST` (zones forced in the drawing), if set.
fn test_damage() -> Option<i32> {
    std::env::var("LM24_DAMAGE_TEST").ok()?.parse().ok()
}

/// The positions of a dented mesh: `base + axis_x·dx + axis_z·dz` per vertex.
pub fn dent_positions(
    base: &[[f32; 3]],
    v: &BodyVertices,
    desl: &[[i32; 3]],
) -> Vec<[f32; 3]> {
    base.iter()
        .zip(&v.model)
        .map(|(p, &m)| {
            let d = desl.get(m as usize).copied().unwrap_or([0; 3]);
            let (dx, dz) = (d[0] as f32, d[2] as f32);
            std::array::from_fn(|k| p[k] + v.axis_x[k] * dx + v.axis_z[k] * dz)
        })
        .collect()
}

/// Dents the body meshes when the damage zones change.
pub fn dent_cars(
    race: Option<Res<crate::Race>>,
    light: Option<Res<crate::car_light::CarsLight>>,
    bodies: Query<(Entity, &BodyVertices, &Mesh3d)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    mut state: Local<DentedState>,
) {
    let (Some(race), Some(light), Some(mut meshes)) = (race, light, meshes) else {
        state.groups.clear();
        state.meshes.clear();
        return;
    };
    let c = &race.0;
    if !state.counted && !bodies.is_empty() {
        state.counted = true;
        let mut by_car: HashMap<usize, (usize, usize)> = HashMap::new();
        for (_, v, _) in &bodies {
            let e = by_car.entry(v.car).or_default();
            e.0 += 1;
            e.1 += v.model.len();
        }
        let mut k: Vec<_> = by_car.into_iter().collect();
        k.sort();
        println!(
            "dented: body meshes per car (car, (meshes, vertices)) {k:?}; LM24_DAMAGE_TEST={:?}",
            test_damage()
        );
    }
    let test = test_damage();
    for (e, v, mesh) in &bodies {
        let zones = if let Some(n) = test {
            [n; ZONES]
        } else if v.car == 0 {
            // The repair in the pits (`FUN_0047b4f0`): each zone minus the fraction already done.
            let f = c.player.view_repair;
            c.player.car.damage_zones.map(|z| (z as f32 - z as f32 * f).floor() as i32)
        } else {
            match c.ai.get(v.car - 1) {
                Some(i) => i.car.damage_zones,
                None => continue,
            }
        };
        let Some(m) = meshes.get_mut(&mesh.0) else { continue };
        let (base, last) = state.meshes.entry(e).or_insert_with(|| {
            let base = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
                Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) => p.clone(),
                _ => Vec::new(),
            };
            (base, [0; ZONES])
        });
        if *last == zones || base.len() != v.model.len() {
            continue;
        }
        *last = zones;
        let base = base.clone();
        let model = if v.car == 0 {
            &light.car
        } else {
            light.from_ai.get(v.car - 1).unwrap_or(&light.car)
        };
        let (groups, n) = state.groups.entry(v.car).or_insert_with(|| {
            let b = model.mesh.bounds;
            let g = vertex_groups(&model.mesh.vertices, [b[0], b[1]], [b[4], b[5]]);
            (g, model.mesh.vertices.len())
        });
        let desl = displacements(groups, &zones, *n);
        let mut m = m;
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, dent_positions(&base, v, &desl));
        if !state.logged && zones.iter().any(|&z| z != 0) {
            state.logged = true;
            let largest = desl.iter().map(|d| d[0].abs().max(d[2].abs())).max().unwrap_or(0);
            println!(
                "dented: car {} zones {zones:?} | largest offset {largest} u of the model",
                v.car
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lmcar02_groups_and_largest_dented() {
        let root = lm24_core::game_dir::root();
        let Ok(c) = lm24_engine::car::Car::from_install(&root, "LMCAR02") else {
            return;
        };
        let b = c.mesh.bounds;
        let g = vertex_groups(&c.mesh.vertices, [b[0], b[1]], [b[4], b[5]]);
        println!("LMCAR02: {} vertices, bounds {b:?}, groups {:?}", c.mesh.vertices.len(), g.count);
        assert!(g.count.iter().all(|&n| n > 0), "every group has vertices: {:?}", g.count);
        let d = displacements(&g, &[100; ZONES], c.mesh.vertices.len());
        let largest = d.iter().map(|d| d[0].abs().max(d[2].abs())).max().unwrap();
        assert!(largest <= 150 && largest >= 140, "{largest}");
        assert!(d.iter().all(|d| d[1] == 0), "y does not move");
    }

    #[test]
    fn displacement_goes_by_model_axes() {
        let v = BodyVertices {
            car: 0,
            model: vec![1, 0],
            axis_x: [0.0, 0.0, 1.0 / 4096.0],
            axis_z: [1.0 / 4096.0, 0.0, 0.0],
        };
        let base = [[1.0, 2.0, 3.0], [0.0; 3]];
        let desl = [[0, 0, 0], [-4096, 0, 2048]];
        let p = dent_positions(&base, &v, &desl);
        assert_eq!(p[0], [1.5, 2.0, 2.0]);
        assert_eq!(p[1], [0.0; 3]);
    }
}
