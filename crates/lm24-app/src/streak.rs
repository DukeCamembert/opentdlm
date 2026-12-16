//! `LM24_TRACE=<file>`: per-step trace of the player's car, to compare the physics with the
//! original game.
//!
//! Writes a CSV in the units of the original (the car fields with the same offset). Without the
//! variable it does nothing.

use std::fs::File;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

/// The CSV header. Each column names the original offset.
pub const HEADER: &str = "step,pos_x_18,pos_z_20,vel_x_30,vel_y_34,vel_z_38,v_long_262c,v_wheels_4ac,rpm_2524,gear_2520,throttle_24f8,brake_2500,slip_2190,cut_20a0,c25e8,c25ec,c25f0,c25f4,pos_y_1c,steer_25b4,m_a4,m_a6,m_a8,m_aa,m_ac,m_ae,m_b0,m_b2,m_b4,w_8c,w_90,w_94,c2564,c2568,c256c,c2570,c2600,c2108";

/// One row of the trace (the player's car fields after the step).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreakLine {
    pub this_step: u64,
    pub pos: [i32; 3],
    pub vel: [i32; 3],
    pub v_long: i32,
    pub v_wheels: i32,
    pub rpm: i32,
    pub gear: i32,
    pub throttle: i32,
    pub brake: i32,
    pub wheelspin: i32,
    pub cut: bool,
    pub c25e8: [i32; 4],
    /// `car+0x25b4` (steering).
    pub direction: i32,
    /// `car+0xa4..0xb4` (the matrix, 9 × i16).
    pub matrix: [i16; 9],
    /// `car+0x8c/90/94` (angular velocity, world).
    pub ang_vel: [i32; 3],
    /// `car+0x2564/2568/256c/2570` (body).
    pub c2564_2570: [i32; 4],
    pub c2600: i32,
    pub c2108: i32,
}

impl StreakLine {
    /// The row as CSV (without the line end), in the order of [`HEADER`].
    pub fn csv(&self) -> String {
        format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            self.this_step,
            self.pos[0],
            self.pos[2],
            self.vel[0],
            self.vel[1],
            self.vel[2],
            self.v_long,
            self.v_wheels,
            self.rpm,
            self.gear,
            self.throttle,
            self.brake,
            self.wheelspin,
            u8::from(self.cut),
            self.c25e8[0],
            self.c25e8[1],
            self.c25e8[2],
            self.c25e8[3],
            self.extra(),
        )
    }

    fn extra(&self) -> String {
        let mut v: Vec<String> = vec![self.pos[1].to_string(), self.direction.to_string()];
        v.extend(self.matrix.iter().map(|x| x.to_string()));
        v.extend(self.ang_vel.iter().map(|x| x.to_string()));
        v.extend(self.c2564_2570.iter().map(|x| x.to_string()));
        v.push(self.c2600.to_string());
        v.push(self.c2108.to_string());
        v.join(",")
    }
}

fn open(var: &str, header: &str) -> Option<Mutex<File>> {
    let path = std::env::var(var).ok().filter(|s| !s.is_empty())?;
    let mut f = match File::create(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{var}: could not open {path}: {e}");
            return None;
        }
    };
    let _ = writeln!(f, "{header}");
    eprintln!("{var}: recording to {path}");
    Some(Mutex::new(f))
}

fn destination() -> Option<&'static Mutex<File>> {
    static DESTINATION: OnceLock<Option<Mutex<File>>> = OnceLock::new();
    DESTINATION.get_or_init(|| open("LM24_TRACE", HEADER)).as_ref()
}

/// Writes one row if `LM24_TRACE` is set.
pub fn write(line: &StreakLine) {
    if let Some(m) = destination() {
        if let Ok(mut f) = m.lock() {
            let _ = writeln!(f, "{}", line.csv());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_has_so_many_columns_how_header() {
        let l = StreakLine {
            this_step: 7,
            cut: true,
            ..Default::default()
        };
        let n_cab = HEADER.split(',').count();
        assert_eq!(l.csv().split(',').count(), n_cab);
        assert!(l.csv().starts_with("7,"));
        assert_eq!(n_cab, 38);
    }
}
