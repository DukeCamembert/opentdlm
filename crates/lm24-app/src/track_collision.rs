//! The collision of a car with the solid faces of the track (`FUN_00483600` → `FUN_00474f60`).
//!
//! `RaceSimulateCars` runs `FUN_00483600` for every car with `+0x512 == 0` and `+0x538 == 0`
//! (`0x47ae98..0x47aec0`), after the body; only the push limit (`0x4836df`) belongs to the player's
//! car (`DAT_006c1b20 == car+0x55c`). So there is a single code over «a car + its collision state +
//! the track».

use std::ops::{Deref, DerefMut};

use lm24_data::car_contacts;
use lm24_data::car_sim::{self, CarState, POS_SHIFT};
use lm24_engine::ground::GroundTriangle;

use crate::simulation::{
    correct_one_slot, ensure_slots, step_off, pos_world_position,
    AppliedCuts, ImpactWithTrack, PenetrationInput, PenetrationState,
};

/// The track collision state of a car, which passes from one step to the next.
#[derive(Debug, Clone, Default)]
pub struct CollisionStateWithTrack {
    /// The 1st contact of the last step (the index in `ground`), only for those who show or measure
    /// the contact.
    pub wall_contact: Option<usize>,
    /// The body box (`[[car+0x554]+0xcc..0xd6]`, i16 half dimensions in `pos` units). `None`
    /// (default): no contacts.
    pub body_box: Option<lm24_data::car_race::BodyBox>,
    /// The live contacts of the last collision and their `side` (`car+0x4b8/0x560/0x4f8`).
    pub previous_collision_sides: Vec<(usize, u8)>,
    /// The same, being filled during the collision of the step (they become
    /// `previous_collision_sides` at the end).
    pub sides_this_step: Vec<(usize, u8)>,
    /// State of the penetration correction (`FUN_00483600`/`0x474f60`), per contact slot.
    pub penetration: PenetrationState,
    /// `DAT_00a18b88`: set to 0 when the step has contacts and increased by each contact applied
    /// (`s > 0`).
    pub sum_a18b88: i64,
    /// The impacts with the track in this step ([`ImpactWithTrack`]), to be handled by `Race`
    /// (damage and sparks).
    pub impacts_with_track: Vec<ImpactWithTrack>,
}

/// What belongs to the track and is the same for all cars.
#[derive(Clone, Copy)]
pub struct CollisionTrack<'a> {
    /// The ground geometry (all the triangles of the cells), in world space; the contact indices
    /// refer to it.
    pub ground: &'a [GroundTriangle],
    /// `E` (elasticity) of each `SETMATERIAL` of the `.ls`, by material index.
    pub elasticities: &'a [f32],
    /// `E`/`BF`/`MaxBF` per `SETMATERIAL` (`LevelScript::contact_materials`).
    pub materials: &'a [car_contacts::ContactMaterial],
    /// The solid index of [`Self::ground`] (speed only; `None` = walk the whole list).
    pub index: Option<&'a lm24_engine::ground::SolidIndex>,
}

/// A car colliding with the track: the car, its collision state and the track.
pub struct CollisionWithTrack<'a, C, S> {
    pub car: C,
    pub est: S,
    pub track: CollisionTrack<'a>,
    /// `car+0x511` (copied to `DAT_00a18b84` by `FUN_00483600`).
    pub flag_511: bool,
    /// It is the player's car (`DAT_006c1b20 == car+0x55c`): only it has the push limit.
    pub player: bool,
}

impl<'a, C, S> CollisionWithTrack<'a, C, S>
where
    C: Deref<Target = CarState>,
    S: Deref<Target = CollisionStateWithTrack>,
{
    /// The elasticity `E` (Q12) of material `code` (the number of the `SETMATERIAL` in the `.ls`,
    /// `DAT_004bcf7c[material…]`).
    pub fn material_elasticity(&self, code: u8) -> i64 {
        self.track.elasticities
            .get(usize::from(code))
            .map_or(0, |&e| car_contacts::elasticity_q12(e))
    }

    /// The material (`SETMATERIAL`) of the contact: `E` from `elasticities`; `BF`/`MaxBF` from
    /// `materials`.
    pub fn contact_material(&self, code: u8) -> car_contacts::ContactMaterial {
        let mut m = self
            .track.materials
            .get(usize::from(code))
            .copied()
            .unwrap_or_default();
        if self.track.materials.get(usize::from(code)).is_none() {
            m.elasticity = self.material_elasticity(code);
        }
        m
    }

    /// Sets the body box of the player's car (`FUN_00474f60`: 8 corners) and the object box.
    pub fn set_body_box(&mut self, box_: Option<lm24_data::car_race::BodyBox>)
    where
        C: DerefMut,
        S: DerefMut,
    {
        self.est.body_box = box_;
        self.est.wall_contact = None;
    }

    /// The detection (`car_detection`) with the box swept by the step. `None` without a body box.
    pub fn new_detection_contacts(&self) -> Option<lm24_engine::ground::NewContacts> {
        self.new_contacts_with(&[], false)
    }

    /// The repetition inside the response (`FUN_00474f60` runs `FUN_00444050` again with
    /// `[0x6c98e0] = 1`).
    #[cfg(test)]
    pub fn replay_contacts_in_response(
        &self,
        in_from_detection: &[u32],
    ) -> Option<lm24_engine::ground::NewContacts> {
        self.new_contacts_with(in_from_detection, true)
    }

    /// The body box swept by the step (`u`, car frame) and `delta_loc`.
    fn trk_displacement_u(&self) -> [i32; 3] {
        for t in self.track.ground {
            if let Some(l) = t.local {
                if let Some(po) = l.pos_object_u {
                    return std::array::from_fn(|k| {
                        let w = i64::from(l.vertices[0][k]) + i64::from(po[k]);
                        (w - (f64::from(t.vertices[0][k]) * 4096.0).round() as i64) as i32
                    });
                }
            }
        }
        [0; 3]
    }

    /// `car.pos >> 6` in the `u` frame of the `.trk` (where the `local` vertices are).
    fn trk_pos_body_u(&self) -> [i32; 3] {
        let d = self.trk_displacement_u();
        std::array::from_fn(|k| (self.car.pos[k] >> POS_SHIFT).wrapping_add(d[k]))
    }

    fn swept_location_box(&self) -> Option<(lm24_data::car_detection::Limits, [i32; 3])> {
        let b = self.est.body_box?;
        let delta_u: [i32; 3] = std::array::from_fn(|c| {
            self.car.pos[c].wrapping_sub(self.car.prev_pos[c]) >> POS_SHIFT
        });
        let delta_loc = car_sim::world_to_local(&self.car.orient, delta_u);
        let base: lm24_data::car_detection::Limits = [
            b.min[0] >> POS_SHIFT,
            b.max[0] >> POS_SHIFT,
            b.min[1] >> POS_SHIFT,
            b.max[1] >> POS_SHIFT,
            b.min[2] >> POS_SHIFT,
            b.max[2] >> POS_SHIFT,
        ];
        Some((
            lm24_data::car_detection::swept_box(base, delta_loc),
            delta_loc,
        ))
    }

    fn new_contacts_with(
        &self,
        previous: &[u32],
        persistent: bool,
    ) -> Option<lm24_engine::ground::NewContacts> {
        let (limits, delta_loc) = self.swept_location_box()?;
        let e = lm24_engine::ground::NewDetectionInput {
            pos_body_u: self.trk_pos_body_u(),
            orient: &self.car.orient,
            delta_loc,
            limits,
            previous,
            persistent,
        };
        Some(lm24_engine::ground::new_contacts_with_index(self.track.ground, self.track.index, &e))
    }

    /// The object box (`car+0x554 → +0xcc..0xd6`) in `u`, `[min x, max x, …]`.
    fn object_u_box(&self) -> Option<[i16; 6]> {
        self.est.body_box.map(|b| {
            [b.min[0], b.max[0], b.min[1], b.max[1], b.min[2], b.max[2]]
                .map(|v| (v >> POS_SHIFT) as i16)
        })
    }

    /// The distances of the 8 current corners of the object box to the plane of the node.
    pub(crate) fn node_corner_distances(&self, index: usize) -> Option<[i32; 8]> {
        self.corner_distances_with_off(index, [0; 3])
    }

    /// Like [`Self::node_corner_distances`], with the corners moved by the push already added by
    /// the previous contacts.
    pub(crate) fn corner_distances_with_off(&self, index: usize, off: [i32; 3]) -> Option<[i32; 8]> {
        use lm24_data::car_detection as d;
        let (Some(box_), Some(tri)) = (self.object_u_box(), self.track.ground.get(index)) else {
            return None;
        };
        let loc = tri.local?;
        let po = loc.pos_object_u?;
        let pos_u = self.trk_pos_body_u();
        let corners = d::rotated_box_corners(box_, &self.car.orient);
        let r = [0, 1, 2].map(|k| i32::from(loc.vertices[0][k]) + po[k] - pos_u[k] - off[k]);
        let n = [tri.plane_q12[0], tri.plane_q12[1], tri.plane_q12[2]];
        Some(d::distances_to_plane(&corners, r, n))
    }

    /// The normal and depth of the face branch (`side` 1/`0xff`) of `FUN_00474f60` for the node
    /// `index`.
    pub(crate) fn node_face(&self, index: usize, side: u8, off: [i32; 3]) -> Option<([i32; 3], i32)> {
        let dist = self.corner_distances_with_off(index, off)?;
        let q = self.track.ground.get(index)?.plane_q12;
        lm24_data::car_detection::face_depth(side, dist, [q[0], q[1], q[2]])
    }

    /// The `side == 0` branch of `FUN_00474f60` for the node `index` (edge against edge).
    fn node_edge(
        &self,
        index: usize,
        off: [i32; 3],
    ) -> Result<lm24_data::car_detection::EdgeAgainstEdge, [i32; 3]> {
        use lm24_data::car_detection as d;
        let data = self.object_u_box().zip(self.track.ground.get(index)).and_then(|(b, t)| {
            let loc = t.local?;
            Some((b, t, loc, loc.pos_object_u?))
        });
        let Some((box_, tri, loc, po)) = data else {
            return Err([0; 3]);
        };
        let desloc = self.trk_displacement_u();
        let ant: [i32; 3] =
            std::array::from_fn(|k| (self.car.prev_pos[k] >> POS_SHIFT).wrapping_add(desloc[k]));
        let polygon: Vec<[i32; 3]> = loc
            .vertices
            .iter()
            .map(|v| [0, 1, 2].map(|k| i32::from(v[k]) + po[k] - off[k]))
            .collect();
        d::edge_against_edge(
            &polygon,
            [tri.plane_q12[0], tri.plane_q12[1], tri.plane_q12[2]],
            &d::rotated_box_corners(box_, &self.car.previous_orient),
            ant,
            &d::rotated_box_corners(box_, &self.car.orient),
            self.trk_pos_body_u(),
        )
    }

    /// The `side` (`[0x6c978c]`) of a node of the list (`FUN_00474f60`).
    pub(crate) fn node_side(&self, index: usize) -> u8 {
        use lm24_data::car_detection as d;
        if let Some(&(_, l)) = self
            .est.previous_collision_sides
            .iter()
            .find(|&&(i, l)| i == index && l != 0)
        {
            return l;
        }
        let (Some(box_), Some(tri)) = (self.object_u_box(), self.track.ground.get(index)) else {
            return 0;
        };
        let Some(loc) = tri.local else { return 0 };
        let Some(po) = loc.pos_object_u else { return 0 };
        let desloc = self.trk_displacement_u();
        let ant: [i32; 3] =
            std::array::from_fn(|k| (self.car.prev_pos[k] >> POS_SHIFT).wrapping_add(desloc[k]));
        let vs: Vec<[i32; 3]> = loc
            .vertices
            .iter()
            .map(|v| [0, 1, 2].map(|k| i32::from(v[k]) + po[k] - ant[k]))
            .collect();
        let Some(r) = d::reference_vertex(&vs) else { return 0 };
        let corners = d::rotated_box_corners(box_, &self.car.previous_orient);
        let n = [tri.plane_q12[0], tri.plane_q12[1], tri.plane_q12[2]];
        d::side_by_corners(d::distances_to_plane(&corners, r, n)).0
    }

    /// The dependency pre-pass of `FUN_00474f60` ([`lm24_data::car_detection::dependencies`]) over
    /// the list.
    pub fn live_contacts_by_dependency(
        &self,
        contacts: &[lm24_engine::ground::SolidContact],
        flags: &[u8],
    ) -> Vec<bool> {
        use lm24_data::car_detection::{dependencies, ContactToDependency};
        let inputs: Vec<ContactToDependency> = contacts
            .iter()
            .zip(flags)
            .map(|(c, &flag)| {
                let empty = ContactToDependency {
                    vertices: Vec::new(),
                    origin: [0; 3],
                    normal: [0; 3],
                    d: 0,
                    side: 0,
                    flag,
                };
                let (Some(tri), Some(loc)) = (self.track.ground.get(c.index), c.local) else {
                    return empty;
                };
                let Some(po) = loc.pos_object_u else {
                    return empty;
                };
                ContactToDependency {
                    vertices: loc
                        .vertices
                        .iter()
                        .map(|v| [0, 1, 2].map(|k| i32::from(v[k]) + po[k]))
                        .collect(),
                    origin: po,
                    normal: [0, 1, 2].map(|k| i32::from(tri.plane_q12[k])),
                    d: i32::from(tri.plane_q12[3]),
                    side: self.node_side(c.index),
                    flag,
                }
            })
            .collect();
        dependencies(&inputs, inputs.len()).live
    }

    /// `FUN_0047bdc0` on the requested axes over the car orientation.
    pub fn reorient_body_axes(&mut self, world_normal: [i64; 3], axes: [bool; 3]) -> usize
    where
        C: DerefMut,
        S: DerefMut,
    {
        let o = self.car.orient;
        let mut m: car_contacts::ColumnMatrix =
            [[o[0], o[3], o[6]], [o[1], o[4], o[7]], [o[2], o[5], o[8]]];
        let mut w = self.car.ang_vel.map(i64::from);
        let done = car_contacts::reorient_axes(&mut m, world_normal, &mut w, axes);
        self.car.ang_vel = w.map(|x| x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
        if done > 0 {
            for (c, col) in m.iter().enumerate() {
                self.car.orient[c] = col[0];
                self.car.orient[3 + c] = col[1];
                self.car.orient[6 + c] = col[2];
            }
        }
        done
    }

    /// The corner-cut block and the calls of `FUN_0047bdc0` of `FUN_00474f60` for the live contact.
    pub fn reorient_by_cuts(
        &mut self,
        index: usize,
        world_normal: [i64; 3],
        live: usize,
    ) -> AppliedCuts
    where
        C: DerefMut,
        S: DerefMut,
    {
        use lm24_data::car_detection as d;
        let nothing = AppliedCuts::default();
        let Some(aprox) =
            car_contacts::linear_approximation(self.car.vel.map(i64::from), world_normal)
        else {
            return nothing;
        };
        let Some(dist) = self.node_corner_distances(index) else {
            return nothing;
        };
        let side = self.node_side(index);
        let (Some(prof), Some(c)) = (
            d::depths_per_side(side, dist),
            d::winner_corner(side, dist),
        ) else {
            return nothing;
        };
        let cuts = car_contacts::corner_cuts(
            side,
            &prof,
            c,
            aprox,
            live,
            i64::from(self.car.recovery),
            self.flag_511,
        );
        let done = self.reorient_body_axes(world_normal, cuts.axes);
        AppliedCuts {
            done,
            zero: cuts.zero,
        }
    }

    /// The whole list of the detection as [`lm24_engine::ground::SolidContact`], in the recorded
    /// order.
    #[cfg(test)]
    pub fn found_by_new_detection(&self) -> Vec<lm24_engine::ground::SolidContact> {
        self.found_by_new_detection_with_flags()
            .into_iter()
            .map(|(c, _)| c)
            .collect()
    }

    /// Like [`Self::found_by_new_detection`], with the `[0x6c95b4]` of each contact
    /// (`LoggedContact::flag`: 1 = face).
    #[cfg(test)]
    pub fn found_by_new_detection_with_flags(
        &self,
    ) -> Vec<(lm24_engine::ground::SolidContact, u8)> {
        self.found_by_new_detection_with_points()
            .into_iter()
            .map(|(c, f, _)| (c, f))
            .collect()
    }

    /// Like [`Self::found_by_new_detection_with_flags`], with the detection point in the car frame
    /// (`u`).
    pub fn found_by_new_detection_with_points(
        &self,
    ) -> Vec<(lm24_engine::ground::SolidContact, u8, [i32; 3])> {
        let Some(n) = self.new_detection_contacts() else {
            return Vec::new();
        };
        let pos_u = self.car.pos.map(|p| p >> POS_SHIFT);
        let previous_center = pos_world_position(self.car.prev_pos);
        n.list
            .iter()
            .filter_map(|r| {
                let index = r.node as usize;
                let tri = self.track.ground.get(index)?;
                let w = car_sim::local_to_world(&self.car.orient, r.point);
                let point = std::array::from_fn(|k| (w[k] + pos_u[k]) as f32 / 4096.0);
                let from = tri.plane.distance(previous_center);
                let s = if from >= 0.0 { 1.0f32 } else { -1.0 };
                let nm = tri.plane.normal;
                Some((
                    lm24_engine::ground::SolidContact {
                        point,
                        normal_q12: nm.map(|x| (x * s * 4096.0).round() as i64),
                        t: 1.0,
                        face: tri.face,
                        material_code: tri.material_code,
                        index,
                        side: s,
                        local: tri.local,
                    },
                    r.flag,
                    r.point,
                ))
            })
            .collect()
    }

    /// Builds the [`car_contacts::ContactInput`] in the body frame: the world normal rotated by the
    /// car matrix.
    pub fn contact_input(
        &self,
        world_normal: [i64; 3],
        arm: [i64; 3],
        code: u8,
    ) -> car_contacts::ContactInput {
        let l = |v: [i32; 3]| car_sim::world_to_local(&self.car.orient, v).map(i64::from);
        // `0x4782dc`: codes 1/6/9/10 (`0x4a7900[c] & 0x642`) respond with the flattened world
        // normal.
        let world_normal = if lm24_engine::ground::flattened_normal_in_contact(code) {
            car_contacts::flatten_normal(world_normal)
        } else {
            world_normal
        };
        car_contacts::ContactInput {
            normal: l(world_normal.map(|x| x as i32)),
            arm,
            omega: l(self.car.ang_vel),
            v_local: l(self.car.vel),
            mass: i64::from(self.car.bias),
            cut_yaw: self.flag_511,
            without_friction_in_j: self.car.recovery,
            material: self.contact_material(code),
        }
    }

    /// The collision of the car with the solid faces of the track (walls, grandstand).
    pub fn collide_with_solid(&mut self)
    where
        C: DerefMut,
        S: DerefMut,
    {
        self.est.sides_this_step.clear();
        self.collide_with_solid_in_step();
        // The exit of `FUN_00483600`: stores the live contacts and their `side`
        // (`car+0x4b8/0x560/0x4f8`).
        self.est.previous_collision_sides = std::mem::take(&mut self.est.sides_this_step);
        self.car.previous_orient = self.car.orient;
    }

    fn collide_with_solid_in_step(&mut self)
    where
        C: DerefMut,
        S: DerefMut,
    {
        // The list of `FUN_004434f0` (`DAT_006c98d8` contacts); without a body box there are none.
        let found = self.found_by_new_detection_with_points();
        self.est.wall_contact = found.first().map(|(c, ..)| c.index);
        // The counters `+0x4b0`/`+0x4b2` (`FUN_00483600`, `DAT_006c98d8 < 1` or not).
        car_sim::contact_counters(&mut *self.car, !found.is_empty());
        if found.is_empty() {
            self.car.collision_impulse = [0; 3];
            return;
        }
        let contacts: Vec<_> = found.iter().map(|&(c, ..)| c).collect();
        // `[0x6c95b4]` of each contact (1 = face).
        let flags: Vec<u8> = found.iter().map(|&(_, f, _)| f).collect();
        if std::env::var_os("LM24_DEBUG_COLLISION").is_some() {
            eprintln!(
                "COL pos {:?} before {:?} vel {:?} orient_y {:?}",
                self.car.pos,
                self.car.prev_pos,
                self.car.vel,
                [self.car.orient[1], self.car.orient[4], self.car.orient[7]],
            );
            for (c, f, p) in &found {
                eprintln!(
                    "  tri {} mat {} normal {:?} side {} face {f} point {p:?}",
                    c.index,
                    c.material_code,
                    c.normal_q12,
                    self.node_side(c.index),
                );
            }
        }
        let live = self.live_contacts_by_dependency(&contacts, &flags);
        // The local `ω` and `v` on entry (the matrix of `car+0xa4`). The response adds each contact
        // to them.
        let initial_omega: [i64; 3] =
            car_sim::world_to_local(&self.car.orient, self.car.ang_vel).map(i64::from);
        let mut v_local: [i64; 3] =
            car_sim::world_to_local(&self.car.orient, self.car.vel).map(i64::from);
        // The `side` of each live contact (`FUN_00474f60`).
        let sides: Vec<u8> = contacts.iter().map(|c| self.node_side(c.index)).collect();
        for (i, c) in contacts.iter().enumerate() {
            if live[i] {
                self.est.sides_this_step.push((c.index, sides[i]));
            }
        }
        // The lever arm (`6c97dc/e0/e4`): the detection point, which on a face becomes the corner
        // of the box.
        let box_u = self.object_u_box();
        let mut arms: Vec<[i64; 3]> = found
            .iter()
            .enumerate()
            .map(|(i, &(c, flag, p))| {
                match (box_u, self.node_corner_distances(c.index)) {
                    _ if sides[i] == 0 => [0; 3],
                    (Some(box_), Some(dist)) => {
                        lm24_data::car_detection::contact_arm(p, flag, sides[i], dist, box_)
                    }
                    _ => p,
                }
                .map(i64::from)
            })
            .collect();
        // The corner cuts and `FUN_0047bdc0`, which reorients a COPY of the matrix.
        let step_orient = self.car.orient;
        let mut orient_final = step_orient;
        let n_live = live.iter().filter(|&&v| v).count();
        for i in 0..contacts.len() {
            if !live[i] {
                continue;
            }
            // The normal of the cuts is that of the face (`−n` on side 1, `n` on `0xff`).
            let index = contacts[i].index;
            let normal = self
                .node_face(index, sides[i], [0; 3])
                .map_or(contacts[i].normal_q12, |(n, _)| n.map(i64::from));
            let r = self.reorient_by_cuts(index, normal, n_live);
            for k in 0..3 {
                if r.zero[k] {
                    arms[i][k] = 0;
                }
            }
            if r.done > 0 {
                orient_final = self.car.orient;
                self.car.orient = step_orient;
            }
        }
        let mut d_omega_total = [0i64; 3];
        // `DAT_009fd6d8/dc/e0` (0 on entry): the sum of the pushes of the contacts already handled.
        let mut off = [0i32; 3];
        // `DAT_00a18b88 = 0` when there are contacts (`FUN_00483600`), then `+= tab 0x4bcf6c[m]`
        // per applied contact.
        self.est.sum_a18b88 = 0;
        // The impacts of the previous step were already handled by `Race`.
        self.est.impacts_with_track.clear();
        for (idx, &c) in contacts.iter().enumerate() {
            if !live[idx] {
                // Cancelled by the pre-pass (`[0x6c9708] = 0`): does not respond; inactive slot.
                self.slot_push(idx, None, &mut off);
                continue;
            }
            // The normal, the depth (`local_1a8`) and the `n_ref` of the contact.
            let mut arm = arms[idx];
            let e = if sides[idx] == 0 {
                match self.node_edge(c.index, off) {
                    Ok(a) => {
                        if let Some(box_) = box_u {
                            arm =
                                lm24_data::car_detection::edge_arm(box_, &a).map(i64::from);
                        }
                        PenetrationInput {
                            normal: a.normal,
                            depth: a.distance,
                            n_ref: a.n_ref,
                        }
                    }
                    // No edge of the box crosses the plane: the depth stays at `0x7fffffff`.
                    Err(normal) => PenetrationInput {
                        normal,
                        depth: 0x7fff_ffff,
                        n_ref: 0x1000,
                    },
                }
            } else {
                let (normal, depth) = self
                    .node_face(c.index, sides[idx], off)
                    .unwrap_or(([0; 3], 0x7fff_ffff));
                PenetrationInput {
                    normal,
                    depth,
                    n_ref: 0x1000,
                }
            };
            if e.depth < 0 {
                let mut input =
                    self.contact_input(e.normal.map(i64::from), arm, c.material_code);
                // The local velocities already include the previous contacts (`local_1d4..1e8`).
                for k in 0..3 {
                    input.omega[k] = initial_omega[k].saturating_add(d_omega_total[k]);
                }
                input.v_local = v_local;
                let r = car_contacts::resolve_contact(&input);
                if r.s > 0 {
                    self.est.sum_a18b88 += input.material.sum_a18b88;
                    // `0x478a6c`/`0x478a9f`: the damage (`FUN_0047bc20`) and the sparks/sound
                    // (`FUN_0047b980`); `Race` handles them right after this car's dynamics.
                    let b = arm.map(|v| v as i32);
                    let w = car_sim::local_to_world(&self.car.orient, b);
                    self.est.impacts_with_track.push(ImpactWithTrack {
                        arm: b,
                        point: std::array::from_fn(|k| w[k] + (self.car.pos[k] >> 6)),
                        impulse: r.s as i32,
                        friction: r.t_module as i32,
                        sparks: input.material.sparks,
                        material: c.material_code,
                    });
                    for k in 0..3 {
                        v_local[k] += r.dv[k];
                        d_omega_total[k] = d_omega_total[k].saturating_add(r.d_omega[k]);
                    }
                }
            }
            if self.slot_push(idx, Some(e), &mut off) {
                // The step back: the position returns to that of the previous step, with its
                // matrix.
                orient_final = self.car.previous_orient;
                v_local = [0; 3];
            }
        }
        // The matrix and the world velocity, already with the final matrix.
        self.car.orient = orient_final;
        self.car.vel = car_sim::local_to_world(&orient_final, v_local.map(|v| v as i32));
        self.car.collision_impulse = d_omega_total
            .map(|w| w.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
        self.apply_penetration_off(off);
        // `0x4838dd..0x48394d` (only with contacts): with `DAT_00a18b88 > 0`, the friction that
        // stops the car.
        let sum = |v: [i32; 3]| v.iter().fold(0i32, |s, x| s.wrapping_add(x.wrapping_abs()));
        if self.est.sum_a18b88 > 0
            && sum(self.car.ang_vel) < 0xc800
            && sum(self.car.vel) < 0x55a4
        {
            self.car.recovery_timer = self.car.recovery_timer.wrapping_add(1);
        }
    }

    /// Slot `k` of the correction, contact by contact, during the response: adds the correction to
    /// the sum.
    fn slot_push(
        &mut self,
        k: usize,
        e: Option<PenetrationInput>,
        off: &mut [i32; 3],
    ) -> bool
    where
        C: DerefMut,
        S: DerefMut,
    {
        ensure_slots(&mut self.est.penetration.slots, k + 1);
        correct_one_slot(
            &mut self.est.penetration.slots,
            k,
            e.as_ref(),
            self.car.prev_pos,
            self.car.pos,
            off,
        )
    }

    /// The summed offset applied by `FUN_00483600`: the player's clamp and `pos += off << 6`.
    fn apply_penetration_off(&mut self, off: [i32; 3])
    where
        C: DerefMut,
        S: DerefMut,
    {
        let delta =
            std::array::from_fn(|c| self.car.pos[c].wrapping_sub(self.car.prev_pos[c]) >> 6);
        // The clamp only for the player's car (`DAT_006c1b20 == car+0x55c`, `0x4836df`).
        let off = step_off(off, delta, self.player);
        for c in 0..3 {
            self.car.pos[c] = self.car.pos[c].wrapping_add(off[c].wrapping_shl(6));
        }
        self.est.penetration.last_off = off;
    }
}
