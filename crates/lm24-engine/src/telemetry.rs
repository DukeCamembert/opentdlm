//! Telemetry recording of the *Test Car* (`RaceSimulateCars` `0x47a7a1..0x47a9d2`): what screen 33
//! ([`TelemetryData`]) shows after the race.
//!
//! At the start of each `RaceSimulateCars`, with `DAT_006eac2c` (`+0x20c78` of the frontend, the
//! *Test Car* of screens 14/17) on and not paused, the original stores one sample per second of the
//! player's car (`DAT_004bd988`):
//!
//! - index `i = DAT_004bc828 / 30 − 3` (the step counter; clamped at 0);
//! - world velocity `car+0x30/0x38` and that of the previous step `car+0x80/0x88`, each component
//!   `× 0x780` and divided by the constant `0xb11fd3b9 >> 45`;
//! - the speed, the accelerations along and across `v` normalised in Q12 (`FUN_0042a750`), and the
//!   track node.
//!
//! **Nobody zeroes the block between races**: the only writers of `+0x210b4`/`+0x210b8` are
//! `0x47a9c0` and `0x47a9cc`; the whole shared block (`0x6c9fb4`, `0x240bc` bytes) is only zeroed by
//! `Globals_BEGIN` (`RtlZeroMemory`, `0x4503af`), which runs once when the program opens (the latch
//! `0x6ee098`). `frontend.dll` only reads it. So the highest node stays the highest of all test
//! races since start-up, and the arrays keep the old samples beyond the last one. The race starts
//! with the block the menus keep ([`TelemetryRecorder::from_block`]).

use crate::frontend::{TelemetryData, TELEMETRY_SAMPLES};

/// `[0x4a4938]`: divides the velocity (`>> 0x2d`) and the node distance (`>> 0x27`).
pub const M_4A4938: u32 = 0xb11f_d3b9;
/// `[0x4a4928]`: divide o `car+0x4ac × 0x1e` (`>> 0x2a`).
pub const M_4A4928: u32 = 0x4fba_3d0b;
/// `[0x4a4944]`: divides the step counter by 30 (`>> 0x24`).
pub const M_4A4944: u32 = 0x8888_8889;

/// The original's division by a constant: `s ^ ((x ^ s) × m >> k)`, `s = x >> 31`, with a `u32 ×
/// u32 → u64` product and the result cut to 32 bits.
#[must_use]
pub fn divide(x: i32, m: u32, k: u32) -> i32 {
    let s = x >> 31;
    let q = ((u64::from((x ^ s) as u32) * u64::from(m)) >> k) as u32;
    s ^ q as i32
}

/// What the recording reads from the player's car on each `RaceSimulateCars`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CarInTelemetry {
    /// `car+0x30/34/38`: current world velocity (only `x` and `z` count).
    pub speed: [i32; 3],
    /// `car+0x80/84/88`: velocity of the previous step.
    pub previous_speed: [i32; 3],
    /// `car+0x4ac`.
    pub c4ac: i32,
    /// `car+0x540`: the track node.
    pub node: i32,
}

/// The recorder: the four arrays and two counters of the frontend block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelemetryRecorder {
    /// `+0x210b4` (`DAT_006eb068`): the highest node seen.
    pub largest_node: i32,
    /// `+0x210b8` (`DAT_006eb06c`): index of the last sample.
    pub samples: i32,
    /// `+0x210bc` (`DAT_006eb070`).
    pub longitudinal: Vec<i32>,
    /// `+0x218bc` (`DAT_006eb870`).
    pub lateral: Vec<i32>,
    /// `+0x220bc` (`DAT_006ec070`).
    pub speed: Vec<i32>,
    /// `+0x228bc` (`DAT_006ec870`).
    pub position: Vec<i32>,
}

impl Default for TelemetryRecorder {
    fn default() -> Self {
        Self {
            largest_node: 0,
            samples: 0,
            longitudinal: vec![0; TELEMETRY_SAMPLES],
            lateral: vec![0; TELEMETRY_SAMPLES],
            speed: vec![0; TELEMETRY_SAMPLES],
            position: vec![0; TELEMETRY_SAMPLES],
        }
    }
}

impl TelemetryRecorder {
    /// The recorder with what the block already holds (what the previous test race left). The
    /// arrays always have [`TELEMETRY_SAMPLES`] positions (the rest is 0, like the zeroed block).
    #[must_use]
    pub fn from_block(d: &TelemetryData) -> Self {
        let full = |v: &Vec<i32>| {
            let mut v = v.clone();
            v.resize(TELEMETRY_SAMPLES, 0);
            v
        };
        Self {
            largest_node: d.positions_per_lap,
            samples: d.samples,
            longitudinal: full(&d.longitudinal),
            lateral: full(&d.lateral),
            speed: full(&d.speed),
            position: full(&d.position),
        }
    }

    /// One pass through `0x47a7a1..0x47a9d2`. `step_4bc828` is `DAT_004bc828` at that moment. The
    /// caller only runs it with `+0x20c78` on and not paused.
    pub fn save(&mut self, c: &CarInTelemetry, step_4bc828: i32) {
        let world = |x: i32| divide(x.wrapping_mul(0x780), M_4A4938, 0x2d);
        let vx = world(c.speed[0]);
        let vz = world(c.speed[2]);
        let dx = vx.wrapping_sub(world(c.previous_speed[0]));
        let dz = vz.wrapping_sub(world(c.previous_speed[2]));
        let v = lm24_data::car_contacts::normalize_q12([vx, 0, vz]);
        let sp = divide(c.c4ac.wrapping_mul(0x1e), M_4A4928, 0x2a);
        let i = (divide(step_4bc828, M_4A4944, 0x24) - 3).max(0);
        if c.node >= 0 {
            let a = (sp >> 1).wrapping_abs().min(0xff);
            if let Ok(k) = usize::try_from(i) {
                if k < TELEMETRY_SAMPLES {
                    let q = |p: i32| (p.wrapping_mul(0x1e) >> 0x11) + 0x80;
                    self.longitudinal[k] = q(v[0].wrapping_mul(dx).wrapping_add(v[2].wrapping_mul(dz)));
                    self.lateral[k] = q(dz.wrapping_mul(v[0]).wrapping_sub(dx.wrapping_mul(v[2])));
                    self.speed[k] = a;
                    self.position[k] = c.node;
                }
            }
        }
        if self.largest_node < c.node {
            self.largest_node = c.node;
        }
        self.samples = i;
    }

    /// What screen 33 reads (block `+0x210b4..`).
    #[must_use]
    pub fn data(&self) -> TelemetryData {
        TelemetryData {
            positions_per_lap: self.largest_node,
            samples: self.samples,
            longitudinal: self.longitudinal.clone(),
            lateral: self.lateral.clone(),
            speed: self.speed.clone(),
            position: self.position.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_division() {
        assert_eq!(divide(89, M_4A4944, 0x24), 2);
        assert_eq!(divide(90, M_4A4944, 0x24), 3);
        assert_eq!(divide(3000, M_4A4944, 0x24), 100);
        assert_eq!(divide(-1, M_4A4944, 0x24), -1);
        assert_eq!(divide(-30, M_4A4944, 0x24), -1);
        assert_eq!(divide(-31, M_4A4944, 0x24), -2);
    }

    /// The block is not zeroed between races: the next race starts with what the previous one left
    /// and the highest node stays the highest of both.
    #[test]
    fn the_next_race_starts_with_the_previous_block() {
        let c = CarInTelemetry { speed: [0, 0, 100], previous_speed: [0, 0, 100], c4ac: 0, node: 40 };
        let mut g = TelemetryRecorder::default();
        g.save(&c, 30 * 8);
        let block = g.data();
        let mut h = TelemetryRecorder::from_block(&block);
        assert_eq!(h, g);
        h.save(&CarInTelemetry { node: 12, ..c }, 0);
        assert_eq!((h.largest_node, h.samples), (40, 0), "the previous race's highest node stays");
        assert_eq!(h.position[5], 40, "the old samples stay beyond the last one");
        let empty = TelemetryRecorder::from_block(&TelemetryData::default());
        assert_eq!(empty, TelemetryRecorder::default());
    }

    #[test]
    fn one_sample_per_second_leave_from_step_90() {
        let mut g = TelemetryRecorder::default();
        let c = CarInTelemetry {
            speed: [0, 0, 20_000],
            previous_speed: [0, 0, 19_000],
            c4ac: 0,
            node: 7,
        };
        g.save(&c, 0);
        assert_eq!((g.samples, g.largest_node, g.position[0]), (0, 7, 7));
        g.save(&CarInTelemetry { node: 9, ..c }, 150);
        assert_eq!((g.samples, g.largest_node, g.position[2]), (2, 9, 9));
        g.save(&CarInTelemetry { node: 3, ..c }, 180);
        assert_eq!((g.samples, g.largest_node, g.position[3]), (3, 9, 3));
        let vz = divide(20_000 * 0x780, M_4A4938, 0x2d);
        let dz = vz - divide(19_000 * 0x780, M_4A4938, 0x2d);
        let v = lm24_data::car_contacts::normalize_q12([0, 0, vz]);
        assert_eq!(g.longitudinal[3], ((v[2] * dz * 0x1e) >> 0x11) + 0x80);
        assert!(g.longitudinal[3] > 0x80);
        assert_eq!(g.lateral[3], 0x80);
        g.save(&c, 30 * (0x200 + 3));
        assert_eq!(g.samples, 0x200);
        let before = g.clone();
        g.save(&CarInTelemetry { node: -1, ..c }, 120);
        assert_eq!((g.samples, &g.position), (1, &before.position));
    }

    #[test]
    fn speed_is_4ac_cut_0xff_half() {
        let mut g = TelemetryRecorder::default();
        let c = CarInTelemetry { c4ac: 0x2242, node: 0, ..Default::default() };
        g.save(&c, 0);
        let sp = divide(0x2242 * 0x1e, M_4A4928, 0x2a);
        assert_eq!(g.speed[0], (sp >> 1).min(0xff));
        g.save(&CarInTelemetry { c4ac: 0x7fff_ffff / 0x1e, ..c }, 0);
        assert_eq!(g.speed[0], 0xff);
        assert_eq!((g.longitudinal[0], g.lateral[0]), (0x80, 0x80));
    }
}
