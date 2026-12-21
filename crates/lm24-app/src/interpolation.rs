//! **Interpolation** (improvement; the *Interpolation* line of screen 8).
//!
//! The race runs at 30 steps per second (the `FixedStepper` of the `Race`), like the original's
//! `RaceFrame`. Without interpolation, each frame shows the last step: at 144 frames per second, the
//! same position repeats almost 5 times. With it, each frame draws the cars and the camera **between
//! the last two steps**, at the fraction of the step that has already passed (the clock's `alpha`).
//! The picture is up to one step (about 33 ms) behind the physics; the physics, the AI and the sound
//! do not change.
//!
//! - **The cars:** each car has the pose of the previous step and of the current one (world position
//!   and the raw matrix of the `orient`). The in-between pose gives the correction
//!   `delta = in_between_pose · current_pose⁻¹`, which moves what was drawn at the current pose to
//!   the in-between pose. The body, the wheels and the shine (`car_with_raw_matrix`), the shadow,
//!   the lights, the light glows and the lens flare use it.
//! - **The camera:** the position and rotation of the camera of each step, mixed the same way
//!   (`apply_camera`). The free camera and the pack camera (tools) are not interpolated.
//! - **Jumps are not interpolated:** a camera cut (`0x6fd414`: start, restart, look back, pit gate),
//!   a car that moves more than [`MAX_JUMP_E`] in one step (the repositioner), a camera that jumps
//!   more than that or turns more than [`MAX_ROTATION`] in one step, and any change without a step
//!   (the name screen, the pause).
//! - **Stays at 30 Hz:** the particles, the sparks, the tyre marks, the headlights on the track, the
//!   rain and the rest of what is drawn in the world without being tied to a car.
//!
//! With several steps in the same frame (`n`), the in-between pose is that of step `n` moved back
//! `(1 − alpha)/n` of the path made in this frame: with `n = 1` it is the usual
//! `previous + (current − previous)·alpha`.

use bevy::math::Affine3A;
use bevy::prelude::*;

/// A car that moves more than this in one step jumped (the repositioner, the pits): it is not
/// interpolated. Our choice, not the original's: the car is ~0.19 E long and at 400 km/h moves
/// ~0.15 E per step.
pub const MAX_JUMP_E: f32 = 0.5;

/// A camera that turns more than this in one step changed view: it is not interpolated (our choice).
pub const MAX_ROTATION: f32 = std::f32::consts::FRAC_PI_4;

/// The pose of a car in one step: the world position (E) and the raw matrix of the `orient` (the
/// one the original's drawing uses; it is not quite orthonormal).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub pos: Vec3,
    pub matrix: Mat3,
}

impl Pose {
    fn affine(&self) -> Affine3A {
        Affine3A::from_mat3_translation(self.matrix, self.pos)
    }

    /// The pose at `t` of the way from `a` to `b` (the position and each matrix column in a
    /// straight line).
    pub fn between(a: &Pose, b: &Pose, t: f32) -> Pose {
        Pose {
            pos: a.pos.lerp(b.pos, t),
            matrix: Mat3::from_cols(
                a.matrix.x_axis.lerp(b.matrix.x_axis, t),
                a.matrix.y_axis.lerp(b.matrix.y_axis, t),
                a.matrix.z_axis.lerp(b.matrix.z_axis, t),
            ),
        }
    }
}

/// The interpolation state of this frame.
#[derive(Resource, Debug, Default)]
pub struct Interpolation {
    /// The *Interpolation* line is on and there is a race.
    pub on: bool,
    /// The fraction of the way between the previous and the current pose (1 = the current one, no
    /// interpolation).
    pub t: f32,
    /// There was a step in this frame.
    pub new_step: bool,
    /// The step of this frame cut the camera (`0x6fd414`).
    pub cut: bool,
    previous: Vec<Pose>,
    current: Vec<Pose>,
    steps: Option<u64>,
    n: u32,
    deltas: Vec<Affine3A>,
    previous_camera: Option<(Vec3, Quat)>,
    current_camera: Option<(Vec3, Quat)>,
}

impl Interpolation {
    /// Stores the poses of this frame. `steps` is the clock's total of steps, `alpha` the fraction
    /// of the step that has passed, `poses` that of each car (0 = the player, `k` = `ai[k − 1]`),
    /// `cut` the camera cut of the last step.
    pub fn store(&mut self, steps: u64, alpha: f32, poses: Vec<Pose>, cut: bool, on: bool) {
        self.on = on;
        self.new_step = false;
        self.cut = false;
        match self.steps {
            Some(p) if steps > p && poses.len() == self.current.len() => {
                self.n = (steps - p).min(u64::from(u32::MAX)) as u32;
                self.previous = std::mem::replace(&mut self.current, poses);
                self.new_step = true;
                self.cut = cut;
                for (a, b) in self.previous.iter_mut().zip(&self.current) {
                    if cut || a.pos.distance(b.pos) > MAX_JUMP_E {
                        *a = *b;
                    }
                }
            }
            // No step: the poses only change through something other than the physics (the name
            // screen, a restart).
            Some(p) if steps == p && poses == self.current => {}
            _ => {
                self.previous.clone_from(&poses);
                self.current = poses;
                self.n = 1;
                self.cut = true;
            }
        }
        self.steps = Some(steps);
        let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
        self.t = if on { 1.0 - (1.0 - alpha) / self.n.max(1) as f32 } else { 1.0 };
        let t = self.t;
        self.deltas = self
            .previous
            .iter()
            .zip(&self.current)
            .map(|(a, b)| {
                if !on || a == b || b.matrix.determinant().abs() < 1e-6 {
                    return Affine3A::IDENTITY;
                }
                Pose::between(a, b, t).affine() * b.affine().inverse()
            })
            .collect();
    }

    /// The correction of car `car`: moves what was drawn at the step's pose to this frame's pose
    /// (the identity without interpolation).
    pub fn delta(&self, car: usize) -> Affine3A {
        self.deltas.get(car).copied().unwrap_or(Affine3A::IDENTITY)
    }

    /// A point of car `car`, computed at the step's pose, moved to this frame's pose.
    pub fn point(&self, car: usize, p: Vec3) -> Vec3 {
        self.delta(car).transform_point3(p)
    }

    /// This frame's camera from the step's camera (`base`). `follow` is false with the free camera
    /// or the pack camera: there the camera is that of each frame.
    pub fn camera(&mut self, base: Transform, follow: bool) -> Transform {
        let b = (base.translation, base.rotation);
        if !self.on || !follow {
            self.previous_camera = None;
            self.current_camera = None;
            return base;
        }
        let jumps = |a: (Vec3, Quat), b: (Vec3, Quat)| {
            a.0.distance(b.0) > MAX_JUMP_E || a.1.angle_between(b.1) > MAX_ROTATION
        };
        if self.new_step {
            self.previous_camera = match self.current_camera {
                Some(a) if !self.cut && !jumps(a, b) => Some(a),
                _ => Some(b),
            };
            self.current_camera = Some(b);
        } else if self.current_camera != Some(b) {
            // The camera changed without a step (the pause, the window): it is the current one.
            self.previous_camera = Some(b);
            self.current_camera = Some(b);
        }
        let (Some(a), Some(c)) = (self.previous_camera, self.current_camera) else {
            return base;
        };
        Transform {
            translation: a.0.lerp(c.0, self.t),
            rotation: a.1.slerp(c.1, self.t),
            scale: base.scale,
        }
    }
}

/// The pose of each car of the race (0 = the player, `k` = `ai[k − 1]`).
fn race_poses(c: &crate::race::Race) -> Vec<Pose> {
    let pose = |pos: [f32; 3], orient: &[i16; 9]| Pose {
        pos: Vec3::from(pos),
        matrix: crate::orient_matrix(orient),
    };
    std::iter::once(pose(c.player.world_position(), &c.player.car.orient))
        .chain(c.ai.iter().map(|a| pose(a.world_position(), &a.car.orient)))
        .collect()
}

/// Stores the poses of this frame, after the race step and before the camera and the drawing.
pub fn store_the_poses(
    race: Option<Res<crate::Race>>,
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    menus: Option<Res<crate::menus::AppMenus>>,
    mut interpolation: ResMut<Interpolation>,
) {
    let option = menus.is_some_and(|m| m.0.menus.options.detail.interpolation);
    let Some(race) = race else {
        if interpolation.steps.is_some() || interpolation.on {
            *interpolation = Interpolation::default();
        }
        return;
    };
    let c = &race.0;
    let cut = drawing.is_some_and(|d| d.cut_in_this_frame);
    let before = interpolation.on;
    interpolation.store(c.clock.total_steps(), c.clock.alpha(), race_poses(c), cut, option);
    if interpolation.on != before {
        println!("interpolation: {}", if interpolation.on { "on" } else { "off" });
    }
}

/// The run condition of the drawing systems tied to the cars: they run with a new step and, with
/// interpolation on, in every frame (the pose changes in each one).
pub fn new_image_or_interpolated(
    new: Res<crate::drawing_bevy::NewImage>,
    interpolation: Option<Res<Interpolation>>,
) -> bool {
    new.0 || interpolation.is_some_and(|i| i.on)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f32, heading: f32) -> Pose {
        Pose {
            pos: Vec3::new(x, 0.0, 0.0),
            matrix: Mat3::from_rotation_y(heading),
        }
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-4
    }

    #[test]
    fn halfway_through_the_step_the_car_is_halfway() {
        let mut i = Interpolation::default();
        i.store(10, 0.0, vec![pose(0.0, 0.0)], false, true);
        i.store(11, 0.5, vec![pose(0.1, 0.0)], false, true);
        assert!(i.new_step);
        assert!((i.t - 0.5).abs() < 1e-6);
        // The point drawn at the current pose (the car's centre) goes to the middle of the way.
        assert!(near(i.point(0, Vec3::new(0.1, 0.0, 0.0)), Vec3::new(0.05, 0.0, 0.0)));
        // A frame without a step, later in the same step, moves further.
        i.store(11, 0.75, vec![pose(0.1, 0.0)], false, true);
        assert!(!i.new_step);
        assert!(near(i.point(0, Vec3::new(0.1, 0.0, 0.0)), Vec3::new(0.075, 0.0, 0.0)));
    }

    #[test]
    fn rotation_is_interpolated_too() {
        let mut i = Interpolation::default();
        let q = std::f32::consts::FRAC_PI_8;
        i.store(1, 0.0, vec![pose(0.0, 0.0)], false, true);
        i.store(2, 0.5, vec![pose(0.0, q)], false, true);
        // A point in front of the car, drawn at the current pose, ends up halfway along the arc.
        let front = Mat3::from_rotation_y(q) * Vec3::Z;
        let middle = i.point(0, front);
        let angle = middle.x.atan2(middle.z);
        assert!((angle - q / 2.0).abs() < 0.01, "{angle}");
    }

    #[test]
    fn off_keeps_the_step_pose() {
        let mut i = Interpolation::default();
        i.store(1, 0.0, vec![pose(0.0, 0.0)], false, false);
        i.store(2, 0.5, vec![pose(0.1, 0.0)], false, false);
        assert_eq!(i.t, 1.0);
        assert_eq!(i.delta(0), Affine3A::IDENTITY);
        let base = Transform::from_xyz(1.0, 2.0, 3.0);
        assert_eq!(i.camera(base, true), base);
    }

    #[test]
    fn jumps_and_cuts_are_not_interpolated() {
        let mut i = Interpolation::default();
        i.store(1, 0.0, vec![pose(0.0, 0.0), pose(0.0, 0.0)], false, true);
        // Car 1 jumps (the repositioner); car 0 moves normally.
        i.store(2, 0.5, vec![pose(0.1, 0.0), pose(2.0, 0.0)], false, true);
        assert_ne!(i.delta(0), Affine3A::IDENTITY);
        assert_eq!(i.delta(1), Affine3A::IDENTITY);
        // A camera cut: no car is interpolated.
        i.store(3, 0.5, vec![pose(0.2, 0.0), pose(2.1, 0.0)], true, true);
        assert!(i.cut);
        assert_eq!(i.delta(0), Affine3A::IDENTITY);
        assert_eq!(i.delta(1), Affine3A::IDENTITY);
        // A pose changed without a step (the name screen) is the current one at once.
        i.store(3, 0.9, vec![pose(5.0, 0.0), pose(2.1, 0.0)], false, true);
        assert_eq!(i.delta(0), Affine3A::IDENTITY);
    }

    #[test]
    fn with_two_steps_in_the_frame_it_moves_back_half() {
        let mut i = Interpolation::default();
        i.store(1, 0.0, vec![pose(0.0, 0.0)], false, true);
        // Two steps of 0.1 E each; half a step to go: the frame is 0.05 E behind the end.
        i.store(3, 0.5, vec![pose(0.2, 0.0)], false, true);
        assert!(near(i.point(0, Vec3::new(0.2, 0.0, 0.0)), Vec3::new(0.15, 0.0, 0.0)));
    }

    #[test]
    fn the_camera_mixes_the_two_steps_and_cuts_on_jumps() {
        let mut i = Interpolation::default();
        let c0 = Transform::from_xyz(0.0, 0.0, 0.0);
        let c1 = Transform::from_xyz(0.1, 0.0, 0.0);
        i.store(1, 0.0, vec![pose(0.0, 0.0)], false, true);
        assert_eq!(i.camera(c0, true), c0);
        i.store(2, 0.5, vec![pose(0.1, 0.0)], false, true);
        assert!(near(i.camera(c1, true).translation, Vec3::new(0.05, 0.0, 0.0)));
        // Without a step, the same step camera keeps being mixed with the new alpha.
        i.store(2, 0.75, vec![pose(0.1, 0.0)], false, true);
        assert!(near(i.camera(c1, true).translation, Vec3::new(0.075, 0.0, 0.0)));
        // A camera that turns half a circle in one step is a new view.
        let turned = c1.with_rotation(Quat::from_rotation_y(std::f32::consts::PI));
        i.store(3, 0.5, vec![pose(0.2, 0.0)], false, true);
        assert_eq!(i.camera(turned, true), turned);
        // The free camera is that of each frame.
        let free = Transform::from_xyz(9.0, 9.0, 9.0);
        assert_eq!(i.camera(free, false), free);
    }
}
