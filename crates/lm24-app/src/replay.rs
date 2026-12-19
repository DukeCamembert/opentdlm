//! The race replay (*REPLAY* in the cups, types 1 and 2).
//!
//! The original does not store images: it stores the initial state and the keys of each step, and
//! runs the race again.
//! - Recording (`4bdb1c = 1`): `FUN_0042baa0` snapshots the cars, both random generators, the
//!   time and the weather (`FUN_0042cdf0`), and `FUN_0042db20` stores the input of each step, up
//!   to 54000.
//! - Playing: `FUN_0042baa0` (state 3) restores the snapshot and `FUN_0042db20` returns the
//!   stored inputs.
//! - In the other types the variant can also arm the recording (type 5, `FUN_00426d20`
//!   `0x426f56`: `4bdb2a = 1`, `4bdb1c = 0`), but only branch 1/2 of `FUN_0041d1e0` (`0x41d503`)
//!   and the replay ends (`0x47a53a`, `0x47a594`, `0x47b441`) start playing it (`4bdb1c = 3`); the
//!   `.rac` that would store it is switched off (`0x42bd0b`). With no player, it is not ported.

use lm24_engine::input::{Device, InputState, Mapping};

use crate::race::Race;
use crate::frame::{Weather, Clock};
use crate::frame_link::FrameBinding;
use lm24_engine::particles::Generator;

/// `0xd2f0`: the steps that fit in the block.
pub const WRITABLE_STEPS: usize = 54_000;
/// The record of the `.trk` table with the replay symbol: `(0x6f4c68 − 0x6f43d0) / 0x28`.
pub const SYMBOL_RECORD: usize = 0x37;

/// The blinking symbol (`FUN_0040c310`): at `(width − 0x4a, 0x14)`, 15 frames on and 15 off.
pub fn symbol(counter: u64) -> bool {
    counter % 30 < 15
}

/// The state at the 1st step of the race.
struct Start {
    race: Race,
    /// O `0x6f239c` e o `0x6f23a0`.
    generators: (Generator, Generator),
    frames: i32,
    clock: Clock,
    weather: Weather,
}

/// The player input the step reads: the keyboard (and the gamepad buttons, in the same device), the
/// gamepad mapping, the steering wheel alongside and the device in use. The original records the
/// whole input of the step (`FUN_0042db20`); recording only the device left the wheel and the
/// gamepad read live during the replay.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordedInput {
    device: Device,
    controller: Option<Mapping>,
    steering_wheel: Option<(Device, Mapping)>,
    analog_in_usage: bool,
    keyboard_in_usage: bool,
}

impl RecordedInput {
    fn from(e: &InputState) -> Self {
        Self {
            device: e.device.clone(),
            controller: e.controller.clone(),
            steering_wheel: e.steering_wheel.clone(),
            analog_in_usage: e.analog_in_usage,
            keyboard_in_usage: e.keyboard_in_usage,
        }
    }

    fn put_into(&self, e: &mut InputState) {
        e.device = self.device.clone();
        e.controller = self.controller.clone();
        e.steering_wheel = self.steering_wheel.clone();
        e.analog_in_usage = self.analog_in_usage;
        e.keyboard_in_usage = self.keyboard_in_usage;
    }
}

/// The recording and the playback.
#[derive(Default)]
pub struct Replay {
    start: Option<Box<Start>>,
    /// The inputs that change, with the step in which they change.
    inputs: Vec<(usize, RecordedInput)>,
    saved: usize,
    /// The next step to play; `None` = not playing.
    this_step: Option<usize>,
    /// The finished race, kept while the replay plays.
    finished: Option<Box<Race>>,
}

impl Replay {
    pub fn playing(&self) -> bool {
        self.this_step.is_some()
    }

    /// `DAT_0068c9f4`: the current step of the replay (Esc only works when `> 0`).
    pub fn index(&self) -> i32 {
        self.this_step.unwrap_or(0) as i32
    }

    /// The restart (`FUN_00427200`/`FUN_00427660`: `4bdb1c = 0`): records again.
    pub fn restart(&mut self) {
        *self = Self::default();
    }

    /// Before each step (`FUN_0042db20`): stores the player's input, or returns the stored one.
    pub fn before_step(&mut self, c: &mut Race, f: &mut FrameBinding) {
        if let Some(i) = self.this_step {
            if i >= self.saved {
                // `4bdb1c = 3`: back to the start.
                self.restore(c, f);
            }
            let i = self.this_step.unwrap_or(0);
            let k = self.inputs.partition_point(|(n, _)| *n <= i);
            if let Some((_, d)) = k.checked_sub(1).and_then(|k| self.inputs.get(k)) {
                d.put_into(&mut c.player.input);
            }
            self.this_step = Some(i + 1);
            return;
        }
        if !matches!(c.session.dat_6ea98c, 1 | 2) || c.finished_race || self.saved >= WRITABLE_STEPS {
            return;
        }
        if self.start.is_none() {
            self.start = Some(Box::new(Start {
                race: c.clone(),
                generators: (f.rng, f.rng_weather),
                frames: f.frames,
                clock: f.clock.clone(),
                weather: f.weather.clone(),
            }));
        }
        let d = RecordedInput::from(&c.player.input);
        if self.inputs.last().is_none_or(|(_, u)| *u != d) {
            self.inputs.push((self.saved, d));
        }
        self.saved += 1;
    }

    /// Starts playing (`FUN_0042baa0`, state 3). `false` without a recording.
    pub fn begin(&mut self, c: &mut Race, f: &mut FrameBinding) -> bool {
        if self.start.is_none() || self.saved == 0 {
            return false;
        }
        if self.finished.is_none() {
            self.finished = Some(Box::new(c.clone()));
        }
        self.restore(c, f);
        println!("replay: {} steps, {} inputs", self.saved, self.inputs.len());
        true
    }

    /// O `FUN_0042c9f0`.
    fn restore(&mut self, c: &mut Race, f: &mut FrameBinding) {
        let Some(i) = self.start.as_deref() else {
            return;
        };
        let clock = c.clock.clone();
        *c = i.race.clone();
        c.clock = clock;
        c.replay_4bc816 = true;
        (f.rng, f.rng_weather) = i.generators;
        f.frames = i.frames;
        f.clock = i.clock.clone();
        f.clock.force = true;
        f.clock.force_colors = true;
        f.weather = i.weather.clone();
        f.chase = None;
        f.cut_6fd414 = true;
        self.this_step = Some(0);
    }

    /// Stops playing: the finished race comes back, with the finish the results show.
    pub fn finish(&mut self, c: &mut Race) -> bool {
        if self.this_step.take().is_none() {
            return false;
        }
        if let Some(a) = self.finished.take() {
            let clock = c.clock.clone();
            *c = *a;
            c.clock = clock;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_link::FrameConfig;
    use lm24_data::keydll::KEYBOARD_DEFAULTS as K;

    #[test]
    fn replay_redoes_race_step_step() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            4,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.session.dat_6ea98c = 2;
        c.release_start();
        c.player.count = -1;
        let mut f = FrameBinding::new(FrameConfig::default(), Weather::default());
        let mut r = Replay::default();
        let run_step = |r: &mut Replay, c: &mut Race, f: &mut FrameBinding| {
            r.before_step(c, f);
            c.smoke.rng = f.rng;
            c.smoke.rand_below = lm24_engine::ai::Draw::from_state(f.rng_weather.state);
            crate::simulation_binding::call_with(c, 1);
            f.rng = c.smoke.rng;
            f.rng_weather = Generator::with_state(c.smoke.rand_below.state());
            let mut v = vec![c.player.car.pos];
            v.extend(c.ai.iter().map(|i| i.car.pos));
            v
        };
        let mut saved = Vec::new();
        for n in 0..900 {
            let keys: &[usize] = match n / 60 % 4 {
                0 | 1 => &[K[0] as usize],
                2 => &[K[0] as usize, K[2] as usize],
                _ => &[K[1] as usize, K[3] as usize],
            };
            c.player.input.device = Device::new();
            for &t in keys {
                c.player.input.device.load_key(t as _);
            }
            saved.push(run_step(&mut r, &mut c, &mut f));
        }
        assert!(saved[0][0] != saved[899][0], "the player moved");
        let (end, t) = (c.player.car.pos, std::time::Instant::now());
        assert!(r.begin(&mut c, &mut f));
        println!("copy of the race: {:?}", t.elapsed());
        assert!(c.replay_4bc816 && r.playing());
        for (n, g) in saved.iter().enumerate() {
            assert_eq!(&run_step(&mut r, &mut c, &mut f), g, "step {n}");
        }
        assert_eq!(r.index(), 900);
        assert_eq!(run_step(&mut r, &mut c, &mut f), saved[0], "back to the start");
        assert!(r.finish(&mut c) && !r.playing());
        assert!(!c.replay_4bc816 && c.player.car.pos == end);
    }

    /// Driven only with the wheel: during the replay the app puts the (idle) wheel back live before
    /// each step, as it does every frame; the replay must give the recorded wheel and go through the
    /// same positions.
    #[test]
    fn replay_redoes_the_steering_wheel() {
        use lm24_engine::input::{AXIS_X, AXIS_Z, MAX_AXIS};
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.session.dat_6ea98c = 1;
        c.release_start();
        c.player.count = -1;
        let mut f = FrameBinding::new(FrameConfig::default(), Weather::default());
        let mut r = Replay::default();
        let idle = Device { analog: true, ..Device::new() };
        let live = |c: &mut Race, d: Device| {
            c.player.input.device = Device::new();
            c.player.input.steering_wheel = Some((d, Mapping::modern_steering_wheel()));
            c.player.input.update_device_in_usage();
        };
        let run_step = |r: &mut Replay, c: &mut Race, f: &mut FrameBinding| {
            r.before_step(c, f);
            c.smoke.rng = f.rng;
            c.smoke.rand_below = lm24_engine::ai::Draw::from_state(f.rng_weather.state);
            crate::simulation_binding::call_with(c, 1);
            f.rng = c.smoke.rng;
            f.rng_weather = Generator::with_state(c.smoke.rand_below.state());
            c.player.car.pos
        };
        let mut saved = Vec::new();
        for n in 0..600 {
            let steer = if n / 100 % 2 == 0 { 0 } else { -0x300 };
            live(&mut c, idle.clone().with_axis(AXIS_Z, MAX_AXIS).with_axis(AXIS_X, steer));
            saved.push(run_step(&mut r, &mut c, &mut f));
        }
        assert!(saved[0] != saved[599], "the player moved with the wheel");
        assert!(r.begin(&mut c, &mut f));
        for (n, g) in saved.iter().enumerate() {
            live(&mut c, idle.clone());
            assert_eq!(run_step(&mut r, &mut c, &mut f), *g, "step {n}");
        }
    }
}
