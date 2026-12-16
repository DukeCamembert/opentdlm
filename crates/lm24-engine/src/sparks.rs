//! Sparks of the car collisions: the original's pool of 32 sparks, `DAT_006c15e8`.
//!
//! | function | address | what it does |
//! |---|---|---|
//! | `FUN_0047b820` | `0x47b820` | creates up to 8 sparks in a collision between cars |
//! | `FUN_0047b980` | `0x47b980` | creates the sparks of a hit against the track |
//! | `FUN_0040d0b0` | `0x40d0b0` | advances the 32, once per step |
//! | `FUN_004031c0` | `0x4031c0` | draws each live spark as a line |
//!
//! An entry has `0x24` B: position (u), velocity, colour and age.

use crate::particles::Random;

/// Number of entries in the pool (`0x40d0e9`).
pub const SPARKS: usize = 0x20;
/// Maximum sparks per collision (`FUN_0047b820`).
pub const MAXIMUM_PER_SHOCK: i32 = 8;
/// Gravity per step on the `y` velocity (`0x40d104`).
pub const GRAVITY: i32 = 0x83;
/// Colour of the line head (`FUN_004031c0`).
pub const HEAD_COLOR: [u8; 3] = [0xff, 0xff, 0x80];
/// Alpha of `SetAlpha(2, 0xffffff80)`, which `DrawLine` puts in each vertex.
pub const ALPHA: u8 = 0x80;

/// An entry of the pool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spark {
    /// `+0x00..0x08`: world position (u).
    pub pos: [i32; 3],
    /// `+0x0c..0x14`: velocity (1/64 units per step).
    pub vel: [i32; 3],
    /// `+0x18..0x1a`: colour `R`, `G`, `B`.
    pub color: [u8; 3],
    /// `+0x1c`: age; `0` = free.
    pub age: i32,
}

/// A line ready to draw (in u).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SparkLine {
    /// The tail (`pos − vel >> 6`) and its colour (that of the entry).
    pub tail: [i32; 3],
    pub tail_color: [u8; 3],
    /// The head (`pos`); its colour is [`HEAD_COLOR`].
    pub head: [i32; 3],
}

/// The pool `DAT_006c15e8` (32 × `0x24` B).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sparks {
    pub inputs: [Spark; SPARKS],
}

impl Default for Sparks {
    fn default() -> Self {
        Self {
            inputs: [Spark::default(); SPARKS],
        }
    }
}

impl Sparks {
    /// How many are alive.
    pub fn live(&self) -> usize {
        self.inputs.iter().filter(|f| f.age != 0).count()
    }

    /// The entry that receives the next spark (`0x47b862..0x47b88a`): the first free one or, if
    /// none, the first with the highest age.
    fn place(&self) -> usize {
        let mut largest = 0;
        let mut chosen = 0;
        for (i, f) in self.inputs.iter().enumerate() {
            if f.age == 0 {
                return i;
            }
            if largest < f.age {
                largest = f.age;
                chosen = i;
            }
        }
        chosen
    }

    /// `FUN_0047b820`: creates `min(|force| >> 7, 8)` sparks at `p` (u) with the mean velocity `v`
    /// of the two cars.
    pub fn light(&mut self, p: [i32; 3], v: [i32; 3], force: i32, rng: &mut impl Random) -> usize {
        let n = (force.wrapping_abs() >> 7).min(MAXIMUM_PER_SHOCK);
        let mut lit = 0;
        for _ in 0..n.max(0) {
            let i = self.place();
            let x = p[0] - 0x2e + rng.rand_module(0x5c);
            let y = p[1] - 0x2e + rng.rand_module(0x5c);
            let z = p[2] - 0x2e + rng.rand_module(0x5c);
            let vx = v[0] - 0x4a0 + rng.rand_module(0x940);
            let vy = rng.rand_module(0x940) + v[1];
            let vz = v[2] - 0x4a0 + rng.rand_module(0x940);
            self.inputs[i] = Spark {
                pos: [x, y, z],
                vel: [vx, vy, vz],
                color: [0xff, 0xff, 0],
                age: 1,
            };
            lit += 1;
        }
        lit
    }

    /// Sparks of a hit against the track (`FUN_0047b980`, the particle part): `n = (max(impulse −
    /// 0x83, 0) + |friction|) >> 8` sparks, at most 8, at `p` (u), based on the car velocity.
    pub fn light_from_impact(
        &mut self,
        p: [i32; 3],
        car_vel: [i32; 3],
        impulse: i32,
        friction: i32,
        rng: &mut impl Random,
    ) -> usize {
        let s = (impulse - 0x83).max(0);
        let n = ((s.wrapping_abs() + friction.wrapping_abs()) >> 8).min(MAXIMUM_PER_SHOCK);
        let mut lit = 0;
        for _ in 0..n.max(0) {
            let i = self.place();
            let x = p[0] - 0x2e + rng.rand_module(0x5c);
            let y = p[1] - 0x2e + rng.rand_module(0x5c);
            let z = p[2] - 0x2e + rng.rand_module(0x5c);
            let vx = (car_vel[0] >> 1) - 0x4a0 + rng.rand_module(0x940);
            let vy = rng.rand_module(0x940);
            let vz = (car_vel[2] >> 1) - 0x4a0 + rng.rand_module(0x940);
            self.inputs[i] = Spark {
                pos: [x, y, z],
                vel: [vx, vy, vz],
                color: [0xff, 0xff, 0],
                age: 1,
            };
            lit += 1;
        }
        lit
    }

    /// `FUN_0040d0b0` (the sparks loop): one step.
    pub fn advance(&mut self) {
        for f in self.inputs.iter_mut() {
            if f.age == 0 {
                continue;
            }
            let vy = f.vel[1].wrapping_sub(GRAVITY);
            let y = (vy >> 6).wrapping_add(f.pos[1]);
            let r = f.color[0].wrapping_add(0xec);
            if r <= 0x40 {
                f.age = 0;
                continue;
            }
            f.age += 1;
            f.color[0] = r;
            if f.color[1] >= 0x28 {
                f.color[1] = f.color[1].wrapping_add(0xd8);
            }
            f.pos[0] = f.pos[0].wrapping_add(f.vel[0] >> 6);
            f.pos[2] = f.pos[2].wrapping_add(f.vel[2] >> 6);
            f.pos[1] = y;
            f.vel[1] = vy;
        }
    }

    /// The lines of `FUN_004031c0`, in entry order (live ones only).
    pub fn lines(&self) -> Vec<SparkLine> {
        self.inputs
            .iter()
            .filter(|f| f.age != 0)
            .map(|f| SparkLine {
                tail: std::array::from_fn(|k| f.pos[k] - (f.vel[k] >> 6)),
                tail_color: f.color,
                head: f.pos,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particles::Generator;

    #[test]
    fn spark_number_force_until_8() {
        let mut g = Generator::with_state(1);
        let mut f = Sparks::default();
        assert_eq!(f.light([0; 3], [0; 3], 0x7f, &mut g), 0);
        assert_eq!(f.light([0; 3], [0; 3], -0x180, &mut g), 3);
        assert_eq!(f.light([0; 3], [0; 3], 0x10000, &mut g), 8);
        assert_eq!(f.live(), 11);
    }

    #[test]
    fn spawn_near_yellow_point_and_skip() {
        let mut g = Generator::with_state(7);
        let mut f = Sparks::default();
        f.light([1000, 2000, 3000], [64, 0, -64], 0x400, &mut g);
        for e in f.inputs.iter().filter(|e| e.age != 0) {
            for k in 0..3 {
                let d = e.pos[k] - [1000, 2000, 3000][k];
                assert!((-0x2e..0x2e).contains(&d), "{d}");
            }
            assert!((0..0x940).contains(&e.vel[1]));
            assert!((64 - 0x4a0..64 + 0x4a0).contains(&e.vel[0]));
            assert_eq!(e.color, [0xff, 0xff, 0]);
            assert_eq!(e.age, 1);
        }
    }

    #[test]
    fn impact_in_track_count_impulse_above_0x83_and_friction() {
        let mut g = Generator::with_state(3);
        let mut f = Sparks::default();
        assert_eq!(f.light_from_impact([0; 3], [0; 3], 0x183, 0, &mut g), 1);
        assert_eq!(f.light_from_impact([0; 3], [0; 3], 0x83, 0x2ff, &mut g), 2);
        assert_eq!(f.light_from_impact([0; 3], [640, 999, 0], 0x10000, 0, &mut g), 8);
        let e = f.inputs.iter().rev().find(|e| e.age != 0).unwrap();
        assert!((320 - 0x4a0..320 + 0x4a0).contains(&e.vel[0]));
        assert!((0..0x940).contains(&e.vel[1]), "the car's vy is not used");
    }

    #[test]
    fn full_replaces_to_more_old() {
        let mut f = Sparks::default();
        for (i, e) in f.inputs.iter_mut().enumerate() {
            e.age = 1 + (i as i32 % 5);
            e.color = [0xff, 0xff, 0];
        }
        assert_eq!(f.place(), 4);
    }

    #[test]
    fn fall_fade_and_die_to_10_step_end() {
        let mut f = Sparks::default();
        f.inputs[0] = Spark {
            pos: [0, 0, 0],
            vel: [640, 0, 0],
            color: [0xff, 0xff, 0],
            age: 1,
        };
        f.advance();
        let e = f.inputs[0];
        assert_eq!(e.vel[1], -0x83);
        assert_eq!(e.pos, [10, -0x83 >> 6, 0]);
        assert_eq!(e.color, [0xff - 20, 0xff - 40, 0]);
        assert_eq!(e.age, 2);
        let mut steps = 1;
        while f.inputs[0].age != 0 {
            f.advance();
            steps += 1;
        }
        assert_eq!(steps, 10);
    }

    #[test]
    fn line_goes_from_tail_head() {
        let mut f = Sparks::default();
        f.inputs[3] = Spark {
            pos: [100, 200, 300],
            vel: [640, -64, 0],
            color: [200, 100, 0],
            age: 4,
        };
        let l = f.lines();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].tail, [90, 201, 300]);
        assert_eq!(l[0].head, [100, 200, 300]);
        assert_eq!(l[0].tail_color, [200, 100, 0]);
    }
}
