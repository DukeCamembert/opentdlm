//! The showcase of the name screen: behind `DrawNameEntry` the original shows only the player's
//! car, rotating over black.
//!
//! - `0x42d950` calls `(*0x6c1a70)()` = `FUN_0040dbb0`, which sets the player's car matrix to the
//!   identity and installs `FUN_0040d7a0` at `0x4bc640` (the camera step of each race frame).
//! - `FUN_0040d7a0` orbits the car: the angle grows with a speed that rises up to a maximum, and
//!   the eye stays at a fixed height above the centre.
//!
//! The orbit advances with a fixed step here, so it does not depend on the frame rate.

use bevy::prelude::*;

/// `FUN_0040d7a0`: the maximum orbit speed (`0x4b0318 < 0x1e`).
pub const MAXIMUM_SPEED: i32 = 0x1e;
/// The height of the eye above the centre (`0x4b0314 = 200`).
pub const EYE_HEIGHT_IN_U: i32 = 200;
/// The centre goes down `0x32` u relative to the car.
pub const CENTER_DESCENT_IN_U: i32 = 0x32;
/// The «identity» matrix of `FUN_0040dbb0` (`+0xa4..0xb4` of the car): the diagonal is `0xfff`, not
/// `0x1000`.
pub const IDENTITY_MATRIX: [i16; 9] = [0xfff, 0, 0, 0, 0xfff, 0, 0, 0, 0xfff];
/// The fixed orbit step.
pub const STEP_IN_S: f32 = 1.0 / 30.0;

/// The orbit state (`0x4b0320` angle, `0x4b0318` speed, `0x4b0324` state).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Orbit {
    pub angle: i32,
    pub speed: i32,
    pub armed: bool,
}

impl Orbit {
    /// One frame of `FUN_0040d7a0` (states 0 and 1; nothing arms 2 and 3): returns the angle index.
    pub fn run_step(&mut self) -> i32 {
        self.angle += self.speed;
        let index = (self.angle + 0x200) & 0xfff;
        if !self.armed {
            self.armed = true;
            self.speed = 0;
            self.angle = 0;
            return 0x200;
        }
        if self.speed < MAXIMUM_SPEED {
            self.speed += 1;
        }
        index
    }
}

fn sine(i: i32) -> i32 {
    i32::from(lm24_data::cos::sin_exact_q12((i & 0xfff) as usize))
}

/// The eye relative to the centre, in u, on the car axes `(right, top, front)`.
pub fn eye_in_u(index: i32) -> [i32; 3] {
    [
        (sine(index) * 3) >> 4,
        EYE_HEIGHT_IN_U,
        (sine(index + 0x400) * 3) >> 4,
    ]
}

/// The eye and centre of the orbit in world space (`E`): `right`/`front` are the car axes on the
/// plane.
pub fn eye_and_center(
    origin: Vec3,
    right: Vec3,
    front: Vec3,
    front_center: f32,
    index: i32,
    k: f32,
) -> (Vec3, Vec3) {
    let center = origin + front * front_center - Vec3::Y * (CENTER_DESCENT_IN_U as f32 * k);
    let o = eye_in_u(index);
    let eye = center + (right * o[0] as f32 + Vec3::Y * o[1] as f32 + front * o[2] as f32) * k;
    (eye, center)
}

/// The showcase state (while the name screen is open).
#[derive(Default)]
pub struct ShowcaseState {
    mounted: bool,
    orbit: Orbit,
    accumulated: f32,
    index: i32,
    /// `+0x664` in `E`, ahead of the origin.
    front_center: f32,
}

/// In `Phase::RecordName`: hides everything but the player's car, clears to black and rotates the
/// camera.
#[allow(clippy::too_many_arguments)]
pub fn name_showcase(
    phase: Res<crate::menus::Phase>,
    race: Option<ResMut<crate::Race>>,
    time: Res<Time>,
    mut state: Local<ShowcaseState>,
    background: Option<ResMut<ClearColor>>,
    mut meshes: Query<(&mut Visibility, Option<&crate::DrawnCarOf>), With<Mesh3d>>,
    mut cameras: Query<(&mut Transform, &mut Projection), lm24_render_bevy::MainCamera>,
) {
    if *phase != crate::menus::Phase::RecordName {
        *state = ShowcaseState::default();
        return;
    }
    let Some(mut race) = race else { return };
    let k = 64.0 / crate::simulation::WORLD_UNITS_PER_POS;
    let origin = Vec3::from(race.0.player.world_position());
    let axis = |orient: &[i16; 9], l: [i32; 3]| {
        let v = lm24_data::car_sim::local_to_world(orient, l);
        Vec3::new(v[0] as f32, 0.0, v[2] as f32).normalize_or_zero()
    };
    if !state.mounted {
        state.mounted = true;
        if let Some(mut f) = background {
            f.0 = Color::BLACK;
        }
        let mut hidden = 0;
        for (mut v, from) in &mut meshes {
            if !from.is_some_and(|d| d.0 == 0) && *v != Visibility::Hidden {
                *v = Visibility::Hidden;
                hidden += 1;
            }
        }
        // `+0x664` (`RaceLoadTrackAndCars`). Without the mesh or `lmcars.ls` there is no recentred
        // box.
        let car_664 = race.0.car_664;
        state.front_center = car_664.unwrap_or(0) as f32 * k;
        println!(
            "name showcase (FUN_0040dbb0/0040d7a0): {hidden} meshes hidden, black background, +0x664 = {car_664:?} u ({:.4} E ahead), car at the identity",
            state.front_center
        );
        // `FUN_0040dbb0`: the player's car matrix at the identity.
        race.0.player.car.orient = IDENTITY_MATRIX;
    }
    let orient = race.0.player.car.orient;
    let (right, front) = (axis(&orient, [4096, 0, 0]), axis(&orient, [0, 0, 4096]));
    // The 1st `FUN_0040d7a0` arms the orbit and returns `0x200`; then one step every `STEP_IN_S`.
    if !state.orbit.armed {
        state.index = state.orbit.run_step();
    }
    state.accumulated += time.delta_secs();
    while state.accumulated >= STEP_IN_S {
        state.accumulated -= STEP_IN_S;
        state.index = state.orbit.run_step();
    }
    let (eye, center) = eye_and_center(
        origin,
        right,
        front,
        state.front_center,
        state.index,
        k,
    );
    for (mut t, mut p) in &mut cameras {
        *t = Transform::from_translation(eye).looking_at(center, Vec3::Y);
        if let Projection::Perspective(pp) = &mut *p {
            pp.fov = crate::GAME_VERTICAL_FOV;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_accelerates_until_30_per_frame_and_begins_in_0x200() {
        let mut o = Orbit::default();
        assert_eq!(o.run_step(), 0x200);
        let mut previous = 0x200;
        let mut steps = Vec::new();
        for _ in 0..60 {
            let i = o.run_step();
            steps.push((i - previous) & 0xfff);
            previous = i;
        }
        assert_eq!(&steps[..4], &[0, 1, 2, 3]);
        assert!(steps[40..].iter().all(|&d| d == MAXIMUM_SPEED));
    }

    #[test]
    fn with_car_identity_orbit_is_in_world_axes() {
        let axis = |l: [i32; 3]| {
            let v = lm24_data::car_sim::local_to_world(&IDENTITY_MATRIX, l);
            Vec3::new(v[0] as f32, 0.0, v[2] as f32).normalize_or_zero()
        };
        let (right, front) = (axis([4096, 0, 0]), axis([0, 0, 4096]));
        assert_eq!((right, front), (Vec3::X, Vec3::Z));
        let k = 1.0 / 64.0;
        let origin = Vec3::new(10.0, 2.0, -5.0);
        let c = |i| eye_and_center(origin, right, front, 0.5, i, k);
        let (_, center) = c(0);
        assert_eq!(center, Vec3::new(10.0, 2.0 - 50.0 / 64.0, -4.5));
        for (i, dx, dz) in [(0, 0.0, 768.0), (0x400, 768.0, 0.0), (0x200, 543.0, 543.0)] {
            let (eye, center) = c(i);
            let d = (eye - center) / k;
            assert!(
                (d.x - dx).abs() <= 1.0 && (d.z - dz).abs() <= 1.0,
                "index {i:#x}: {d:?}"
            );
            assert_eq!(d.y, 200.0);
        }
    }

}
