//! The player's engine and `CarDynamics` in a fixed step.
//!
//! - [`PlayerEngine`]: the tuning that `FUN_00486360` writes to the car and the rpm written by
//!   `CarUpdateBodyPlayer`.
//! - [`step_only_dynamics`]: `CarDynamics` (`0x473e90`, [`car_sim`]). The player's body is
//!   `CarUpdateBodyPlayer` (`0x43a6a0`), in `lm24_data::car_body_step`, and the opponents' is
//!   `CarUpdateBodyAi`; both run in the app.

use lm24_data::car_sim::{self, CarConfig, CarState, StepInputs, StepReport};
use lm24_data::cos::CosFile;

/// Pedal ceiling: `0xF00` = 3840, not `0xFFF`.
pub const CAP_PEDAL: i32 = 0xF00;

/// Idle in game rpm: `0x2ee` = 750 (`0x43ecc6`).
pub const IDLE: i32 = 0x2ee;

/// The fixed reverse ratio `r[0] = car+0x2120` (`FUN_00486360`).
pub const GEAR_RELATION_BEHIND: i32 = -0x13dd0;

/// The player's engine: the tuning written by `FUN_00486360` and the rpm `+0x2524` computed per
/// frame by `CarUpdateBodyPlayer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerEngine {
    /// `+0x20e0`: maximum rpm (tuning[22] `>> 12`).
    pub rpm_max: i32,
    /// `+0x20e4`: maximum torque rpm (tuning[24] `>> 12`).
    pub rpm_peak: i32,
    /// `+0x20e8`: minimum shift rpm (tuning[23] `>> 12`).
    pub rpm_min_pass: i32,
    /// `+0x209c`: upshift/cut-off rpm. Starts at `+0x20e0` (outside `[+0x20e8, +0x20e0]` it becomes
    /// `+0x20e0`).
    pub cut: i32,
    /// `+0x20d0`: wheel perimeter (`radius × 0x274 / 100`) in `u` (`pos >> 6`). Wheel speed comes
    /// in `pos`; the original's `>> 0x12` absorbs the factor 64. `0` = unknown.
    pub perimeter: i32,
    /// `r[0..=6]` = `car+0x2120 + n×4`.
    pub relations: [i32; 7],
    /// `+0x2524`: the rpm read by the automatic gearbox and the HUD.
    pub rpm: i32,
    /// `+0x2528`: current rpm (end of step).
    pub current: i32,
    /// `+0x252c`: rpm of the previous step.
    pub previous: i32,
    /// `+0x20a0`: 1 when the rev limiter acted in this step.
    pub was_cut: bool,
    /// `+0x2190`: wheelspin. In the game it comes from the player's body (`StepOutput::car_2190`);
    /// here only the default 0.
    pub wheelspin: i32,
    /// `+0x534`: drag term of `CarDynamics` (`0x474594`), from the `.car`: `(4000 + 2·field03 +
    /// (field06·140 + field07)·150) / 925` (`FUN_00486360` `0x486821`, `car_fields::derived_534`).
    pub wear_drag: i32,
}

impl Default for PlayerEngine {
    /// Default values of `FUN_00489240` (a car without tuning): `+0x20e0 = 7000`, `+0x20e4 = 5500`,
    /// `+0x20e8 = 6000`, `r[1] = 0x2000`. Other ratios and the perimeter are 0.
    fn default() -> Self {
        let mut relations = [0; 7];
        relations[0] = GEAR_RELATION_BEHIND;
        relations[1] = 0x2000;
        PlayerEngine {
            rpm_max: 7000,
            rpm_peak: 5500,
            rpm_min_pass: 6000,
            cut: 7000,
            perimeter: 0,
            relations,
            rpm: IDLE,
            current: IDLE,
            previous: IDLE,
            was_cut: false,
            wheelspin: 0,
            wear_drag: 0x38a,
        }
    }
}

impl PlayerEngine {
    /// Maps the 27 tuning values (in `.car` order, as in `car_fields`: 15..19 = first to fifth, 20
    /// = sixth, 21 = final drive, 22 = `+0x20e0`, 23 = `+0x20e8`, 24 = `+0x20e4`).
    pub fn from_tuning(fields: &[i32; 27], perimeter: i32) -> Self {
        let final_ = fields[21] as i64;
        let rel = |c: i32| ((c as i64 * final_) >> 12) as i32;
        let mut relations = [0; 7];
        relations[0] = GEAR_RELATION_BEHIND;
        for i in 1..=5 {
            relations[i] = rel(fields[14 + i]);
        }
        // "No sixth gear": field 20 equal to `DAT_00a228c0` (`0x4867b7`), which is `MIN[20] =
        // 0x400` of the limits table (`FUN_00486a20` `0x4872ef`).
        relations[6] = if fields[20] == lm24_data::car_settings::MIN[20] {
            0
        } else {
            rel(fields[20])
        };
        let rpm_max = lm24_data::car_fields::rpm(fields[22]);
        PlayerEngine {
            rpm_max,
            rpm_peak: lm24_data::car_fields::rpm(fields[24]),
            rpm_min_pass: lm24_data::car_fields::rpm(fields[23]),
            cut: rpm_max,
            perimeter,
            relations,
            wear_drag: lm24_data::car_fields::derived_534(fields[3], fields[6], fields[7]),
            ..Default::default()
        }
    }

    /// Resets the rpm (race restart); the tuning stays.
    pub fn restore(&mut self) {
        self.rpm = IDLE;
        self.current = IDLE;
        self.previous = IDLE;
        self.was_cut = false;
    }
}

/// What a step left observable.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// The [`car_sim::step`] report (`CarDynamics`).
    pub dynamics: StepReport,
}

/// Only `CarDynamics` ([`car_sim::step`] with `traction_coef = 0`: traction belongs to the body).
pub fn step_only_dynamics(
    car: &mut CarState,
    cfg: &CarConfig,
    inputs: &StepInputs,
    trig: &CosFile,
) -> Report {
    step_only_dynamics_with(car, cfg, inputs, trig, true)
}

/// [`step_only_dynamics`] with the integration switch ([`car_sim::step_with_integration`]): `false`
/// when the race already integrated the position before the car collisions.
pub fn step_only_dynamics_with(
    car: &mut CarState,
    cfg: &CarConfig,
    inputs: &StepInputs,
    trig: &CosFile,
    integrate: bool,
) -> Report {
    let mut cfg_dynamics = cfg.clone();
    cfg_dynamics.traction_coef = 0;
    let dynamics = car_sim::step_with_integration(car, &cfg_dynamics, inputs, trig, integrate);
    Report { dynamics }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trig() -> CosFile {
        use lm24_data::cos::{cos_of_sin_exact, sin_exact_q12, ENTRIES};
        CosFile {
            sin: (0..ENTRIES).map(sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos_of_sin_exact).collect(),
        }
    }

    #[test]
    fn step_only_dynamics_is_only_car_dynamics() {
        let mut inputs = StepInputs::default();
        inputs.throttle = CAP_PEDAL;
        let mut a = CarState::at_rest();
        a.vel = [0, 0, 8_000];
        let mut b = a.clone();
        step_only_dynamics(&mut a, &CarConfig::default(), &inputs, &trig());
        let mut cfg = CarConfig::default();
        cfg.traction_coef = 0;
        car_sim::step(&mut b, &cfg, &inputs, &trig());
        assert_eq!((a.vel, a.pos, a.ang_vel), (b.vel, b.pos, b.ang_vel));
    }

    #[test]
    fn sixth_gear_some_with_field_20_in_minimum() {
        let mut fields = [0i32; 27];
        fields[21] = 0x1000;
        fields[20] = 0x400;
        assert_eq!(PlayerEngine::from_tuning(&fields, 5).relations[6], 0);
        fields[20] = 0x401;
        assert_eq!(PlayerEngine::from_tuning(&fields, 5).relations[6], 0x401);
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            eprintln!("NOTE: game installation not found; test skipped.");
            return;
        }
        let folder = lm24_core::game_dir::data_dir(&root).join("lmcars").join("Settings");
        for (name, six) in [("LMCAR68", false), ("LMCAR72", false), ("LMCAR02", true), ("LMCAR01", true)] {
            let s = lm24_data::car_settings::CarSettings::open(&folder.join(format!("{name}.car")))
                .expect(".car");
            let m = PlayerEngine::from_tuning(&s.sanitized(), 5);
            assert_eq!(m.relations[6] != 0, six, "{name}: {:?}", m.relations);
        }
    }

    #[test]
    fn tuning_maps_27_values() {
        let mut fields = [0i32; 27];
        fields[15] = 0x3000;
        fields[21] = 0x2000;
        fields[22] = 35_225_600;
        fields[23] = 31_129_600;
        fields[24] = 31_948_800;
        let m = PlayerEngine::from_tuning(&fields, 5);
        assert_eq!(
            (m.rpm_max, m.rpm_min_pass, m.rpm_peak),
            (8600, 7600, 7800)
        );
        assert_eq!(m.relations[1], 0x6000);
        assert_eq!(m.relations[0], GEAR_RELATION_BEHIND);
        assert_eq!(m.relations[6], 0);
        assert_eq!(m.cut, 8600);
    }
}
