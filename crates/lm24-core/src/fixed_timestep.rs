//! The fixed-step clock: physics advances in steps of constant length, independent of the
//! number of frames drawn.
//!
//! In the original, the simulation step (`RaceSimulateCars`, `0x47a5e0`) is a fixed-step loop
//! while the rest of `RaceFrame` (`0x450aa0`) runs once per frame. That ties parts of the logic
//! to the frame rate: on fast machines the menus speed up, a well-known defect.
//!
//! Here drawing runs at whatever rate the machine allows and physics consumes an accumulator:
//! each frame adds the real time elapsed and runs *n* steps of constant length. What is left
//! over is a fraction (`alpha`) that drawing uses to interpolate positions, which gives smooth
//! motion without touching the physics.
//!
//! ```text
//! frame (16.7 ms) -> accumulator += 0.0167 -> 0 steps (step = 33.3 ms)
//! frame (16.7 ms) -> accumulator += 0.0167 -> 1 step  (0.0001 left)  -> alpha ~ 0
//! ```

/// Rate of the original simulation step: 30 steps per second.
pub const SIM_HZ: u32 = 30;

/// Length of one simulation step, in seconds (`1/30`).
pub const SIM_STEP: f32 = 1.0 / SIM_HZ as f32;

/// Time accumulator that turns real time into fixed simulation steps.
///
/// Typical use, once per frame (`real_dt` = seconds since the previous frame):
///
/// ```
/// use lm24_core::fixed_timestep::FixedStepper;
/// let mut stepper = FixedStepper::new();
/// let steps = stepper.advance(1.0 / 60.0); // at 60 fps
/// for _ in 0..steps {
///     // ... one physics step ...
/// }
/// let _alpha = stepper.alpha(); // to interpolate when drawing
/// ```
#[derive(Debug, Clone)]
pub struct FixedStepper {
    step: f32,
    accumulator: f32,
    max_steps: u32,
    /// Steps run since this stepper was created (for the FPS counter).
    total: u64,
}

impl Default for FixedStepper {
    fn default() -> Self {
        Self::new()
    }
}

impl FixedStepper {
    /// A fixed step of `1/30` s (the original rate) and a safety cap of 8 steps per frame, so
    /// that a slow frame (dragging the window, for instance) never starts a "death spiral".
    pub fn new() -> Self {
        Self {
            step: SIM_STEP,
            accumulator: 0.0,
            max_steps: 8,
            total: 0,
        }
    }

    /// Length of one step, in seconds.
    pub fn step(&self) -> f32 {
        self.step
    }

    /// Accumulated time not yet consumed by a step, in seconds.
    pub fn leftover(&self) -> f32 {
        self.accumulator
    }

    /// Fraction (`0.0..1.0`) of the current step already elapsed, to interpolate when drawing.
    pub fn alpha(&self) -> f32 {
        (self.accumulator / self.step).clamp(0.0, 1.0)
    }

    /// How many steps have run since this clock was created (the FPS counter reads it).
    pub fn total_steps(&self) -> u64 {
        self.total
    }

    /// Advances the clock by the real time elapsed and returns how many physics steps must run
    /// in this frame.
    ///
    /// - A negative or `NaN` `real_dt` counts as `0` (the clock never goes back).
    /// - The result never exceeds `max_steps`; the rest stays in the accumulator, capped at
    ///   `max_steps * step` so it cannot grow without bound.
    pub fn advance(&mut self, real_dt: f32) -> u32 {
        let dt = if real_dt.is_finite() && real_dt > 0.0 {
            real_dt
        } else {
            0.0
        };
        self.accumulator += dt;

        let mut steps = 0;
        while self.accumulator >= self.step && steps < self.max_steps {
            self.accumulator -= self.step;
            steps += 1;
        }
        self.total += u64::from(steps);
        // If more than a whole frame of steps is still left, drop the excess: losing simulation
        // time is better than freezing the game.
        let cap = self.step * self.max_steps as f32;
        if self.accumulator > cap {
            self.accumulator = cap;
        }
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_second_at_30_hz_gives_thirty_steps() {
        let mut s = FixedStepper::new();
        let total: u32 = (0..30).map(|_| s.advance(1.0 / 30.0)).sum();
        assert_eq!(total, 30, "1 s of 1/30 s steps must give 30 steps");
    }

    #[test]
    fn physics_does_not_depend_on_the_frame_rate() {
        // The same real time, drawn at very different rates, must give the same number of
        // physics steps (give or take one step of rounding).
        let rates = [30.0_f32, 60.0, 100.0, 144.0, 240.0];
        let mut results = Vec::new();
        for hz in rates {
            let mut s = FixedStepper::new();
            let n = (hz as u32) * 2; // 2 seconds
            let frame = 1.0 / hz;
            let total: u32 = (0..n).map(|_| s.advance(frame)).sum();
            results.push((hz, total));
        }
        let base = results[0].1;
        for (hz, total) in &results {
            assert!(
                (*total as i64 - base as i64).abs() <= 1,
                "{hz} fps gave {total} steps; {} fps gave {base}",
                rates[0]
            );
        }
        assert_eq!(base, 60, "2 s at 30 Hz are 60 steps");
    }

    #[test]
    fn alpha_stays_between_zero_and_one() {
        let mut s = FixedStepper::new();
        s.advance(0.001);
        let a = s.alpha();
        assert!((0.0..1.0).contains(&a), "alpha outside [0,1): {a}");
    }

    #[test]
    fn negative_or_nan_time_changes_nothing() {
        let mut s = FixedStepper::new();
        assert_eq!(s.advance(-5.0), 0);
        assert_eq!(s.advance(f32::NAN), 0);
        assert_eq!(s.advance(f32::INFINITY), 0);
        assert_eq!(s.leftover(), 0.0);
    }
}
