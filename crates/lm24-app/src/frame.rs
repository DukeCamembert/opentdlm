//! The parts of the race frame, ported one to one. First, the presentation (`FUN_00448df0`,
//! 0x448df0): `(*BufferSwap)(mode)` (slot 0x6c9f3c, stdcall) and `[0x6c9c94] = 0`.

/// The `BufferSwap` export of d3dDLL/GlideDLL.
pub trait Presenter {
    fn swap(&mut self, mode: u32);
}

/// The state read/written by `FUN_00448df0`.
pub struct Intro {
    /// The argument: 0 in the normal branch; the value of 0x6ee0d8 in the attract ones.
    pub mode: u32,
    /// 0x6c9c94: read by RaceSimulateCars; the swap closes the frame and clears it.
    pub flag: i32,
}

/// The exact order of the original: 1) BufferSwap(mode); 2) flag = 0.
pub fn present(a: &mut Intro, d: &mut dyn Presenter) {
    d.swap(a.mode);
    a.flag = 0;
}

// The restart of the race (`FUN_004668a0`, 0x4668a0). It reloads neither the track nor the cars.

/// What the restart calls on the engine (without arguments: the 4 of `CALL 0x420940` are ignored).
pub trait RestartEngine {
    /// `FUN_00452cd0`: seeds both Park-Miller generators again.
    fn seed(&mut self);
    /// `FUN_00420940`: the essential part of the start (does not reload the track).
    fn initialize_engine(&mut self);
    /// `FUN_00420b70`: resets cells, objects, cars and caches; turns off the debug camera.
    fn clear_state(&mut self);
    /// `table[DAT_004bd3fc * 6]` (0x4668d6..0x4668e5): the player's car.
    fn player_car(&self) -> usize;
}

/// Globals written directly by `FUN_004668a0`.
pub struct Restart {
    /// 0x6fd860: drawing frames.
    pub drawing_frames: i64,
    /// 0x70fd04: force the light to be recomputed.
    pub force_light: bool,
    /// 0x70fd14: force the colours to be recomputed.
    pub force_colors: bool,
    /// 0x4bc634: the camera car.
    pub camera_car: usize,
    /// 0x70fd10: sky index (outside the 12 bits = invalid).
    pub last_a: u32,
    /// 0x70fd0c: the same.
    pub last_b: u32,
}

/// The order of the original: seed; frames=0; initialize; light/colours; clear; camera=player;
/// invalidate both sky indices.
pub fn restart(m: &mut dyn RestartEngine, r: &mut Restart) {
    m.seed();
    r.drawing_frames = 0;
    m.initialize_engine();
    r.force_light = true;
    r.force_colors = true;
    m.clear_state();
    r.camera_car = m.player_car();
    r.last_b = 0x7fff_ffff;
    r.last_a = 0x7fff_ffff;
}

#[cfg(test)]
mod tests_fr05 {
    use super::*;

    #[derive(Default)]
    struct Duplo {
        order: Vec<&'static str>,
        table: Vec<usize>,
        player: usize,
        load_track: u32,
        debug_camera: u32,
    }
    impl RestartEngine for Duplo {
        fn seed(&mut self) {
            self.order.push("seed");
        }
        fn initialize_engine(&mut self) {
            self.order.push("initialize");
        }
        fn clear_state(&mut self) {
            self.order.push("clear");
            self.debug_camera = 0;
        }
        fn player_car(&self) -> usize {
            self.table[self.player]
        }
    }

    fn state() -> Restart {
        Restart {
            drawing_frames: 99,
            force_light: false,
            force_colors: false,
            camera_car: 77,
            last_a: 5,
            last_b: 6,
        }
    }

    #[test]
    fn order_check() {
        let mut d = Duplo {
            table: vec![10, 11],
            ..Default::default()
        };
        restart(&mut d, &mut state());
        assert_eq!(d.order, vec!["seed", "initialize", "clear"]);
    }

    #[test]
    fn counters() {
        let mut d = Duplo {
            table: vec![10],
            ..Default::default()
        };
        let mut r = state();
        restart(&mut d, &mut r);
        assert_eq!(r.drawing_frames, 0);
        assert!(r.force_light && r.force_colors);
        assert_eq!(r.last_a, 0x7fff_ffff);
        assert_eq!(r.last_b, 0x7fff_ffff);
    }

    #[test]
    fn car_and_from_player() {
        let mut d = Duplo {
            table: vec![100, 101, 102, 103],
            player: 3,
            ..Default::default()
        };
        let mut r = state();
        restart(&mut d, &mut r);
        assert_eq!(r.camera_car, 103);
        d.player = 0;
        restart(&mut d, &mut r);
        assert_eq!(r.camera_car, 100);
    }

    #[test]
    fn track_does_not_reload() {
        let mut d = Duplo {
            table: vec![1],
            ..Default::default()
        };
        restart(&mut d, &mut state());
        assert_eq!(d.load_track, 0);
    }

    #[test]
    fn initialize_one_time_without_arguments() {
        let mut d = Duplo {
            table: vec![1],
            ..Default::default()
        };
        restart(&mut d, &mut state());
        assert_eq!(d.order.iter().filter(|s| **s == "initialize").count(), 1);
    }

    #[test]
    fn debug_camera_turns_off() {
        let mut d = Duplo {
            table: vec![1],
            debug_camera: 1,
            ..Default::default()
        };
        restart(&mut d, &mut state());
        assert_eq!(d.debug_camera, 0);
    }
}

#[cfg(test)]
mod tests_fr09 {
    use super::*;

    #[derive(Default)]
    struct Duplo {
        calls: Vec<u32>,
        flag_view: Option<i32>,
    }
    impl Presenter for Duplo {
        fn swap(&mut self, mode: u32) {
            self.calls.push(mode);
        }
    }

    #[test]
    fn call_one_time_with_zero() {
        let mut a = Intro { mode: 0, flag: 1 };
        let mut d = Duplo::default();
        present(&mut a, &mut d);
        assert_eq!(d.calls, vec![0]);
    }

    #[test]
    fn flag_passes_to_zero() {
        let mut a = Intro { mode: 0, flag: 1 };
        let mut d = Duplo::default();
        present(&mut a, &mut d);
        assert_eq!(a.flag, 0);
    }

    #[test]
    fn mode_passes_intact() {
        let mut a = Intro {
            mode: 0x6ee0d8,
            flag: 1,
        };
        let mut d = Duplo::default();
        present(&mut a, &mut d);
        assert_eq!(d.calls, vec![0x6ee0d8]);
        assert_eq!(a.mode, 0x6ee0d8);
    }

    #[test]
    fn nothing_plus_and_called() {
        let mut a = Intro { mode: 3, flag: 1 };
        let mut d = Duplo::default();
        present(&mut a, &mut d);
        assert_eq!(d.calls.len(), 1);
        assert_eq!(d.flag_view, None);
        present(&mut a, &mut d);
        assert_eq!(d.calls, vec![3, 3]);
    }
}

// ---- the positional samples (FUN_00429990, 0x429990) ----

/// Reach: `d < 0xa794` (42 900 `u`, `0x429a13`); strictly less.
pub const SOUND_RANGE: i32 = 0xa794;
/// The 3rd argument of `PlaySample` (`PUSH 0x3e80`, `0x429a24`): the volume.
pub const EMITTER_VOLUME: i32 = 0x3e80;

/// A record of 0x40 B of table `0x4b0774` (the `POINTSOUND` of the `.ls`, `RunLevelScript`
/// `0x48c0c0..`): position and sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PositionalSample {
    pub pos: [i32; 3],
    pub id: u32,
    pub last: i32,
}

pub trait PositionalSound {
    /// `SoundSetSoundPos(&record, delta)`.
    fn position(&mut self, voice: usize, pos: [i32; 3], delta: i32);
    /// `PlaySample(voice, id, volume, 0)`.
    fn play(&mut self, voice: usize, id: u32, volume: i32);
}

/// `FUN_00429990`: walks `0..n` (the voice is the index). The distance is that of `FUN_0042a750`.
pub fn update_samples(
    samples: &mut [PositionalSample],
    listener: [i32; 3],
    zero_delta_4b0708: bool,
    sound: &mut dyn PositionalSound,
) {
    for (i, p) in samples.iter_mut().enumerate() {
        let v = std::array::from_fn(|k| p.pos[k].wrapping_sub(listener[k]));
        let d = lm24_data::car_sim::normalize(v).0;
        if p.last == 0 {
            p.last = d;
        }
        let delta = if zero_delta_4b0708 { 0 } else { d.wrapping_sub(p.last) };
        p.last = d;
        if d < SOUND_RANGE {
            sound.position(i, p.pos, delta);
            sound.play(i, p.id, EMITTER_VOLUME);
        }
    }
}

/// The integer of the reader of `RunLevelScript` (`FUN_0048a040`): optional `-` and digits, up to
/// the first other character.
fn ls_whole(t: &str) -> Option<i32> {
    let (sign, rest) = match t.strip_prefix('-') {
        Some(r) => (-1i64, r),
        None => (1, t),
    };
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let n: i64 = rest[..end].parse().ok()?;
    Some((sign * n) as i32)
}

/// The table `0x4b0774` filled by `RunLevelScript` (`0x48c0c0..0x48c121`): one record per
/// `POINTSOUND <sample> <x> <y> <z>`.
pub fn ls_emitters(ls: &lm24_data::ls::LevelScript) -> Vec<PositionalSample> {
    ls.commands
        .iter()
        .filter(|c| c.keyword.eq_ignore_ascii_case("POINTSOUND"))
        .filter_map(|c| {
            let n = |i: usize| c.args.get(i).and_then(|t| ls_whole(t));
            Some(PositionalSample {
                id: n(0)? as u32,
                pos: [n(1)?, n(2)?, n(3)?],
                last: 0,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests_fr04 {
    use super::*;

    #[derive(Default)]
    struct Duplo {
        pos: Vec<(usize, [i32; 3], i32)>,
        play: Vec<(usize, u32, i32)>,
    }
    impl PositionalSound for Duplo {
        fn position(&mut self, voice: usize, pos: [i32; 3], delta: i32) {
            self.pos.push((voice, pos, delta));
        }
        fn play(&mut self, voice: usize, id: u32, volume: i32) {
            self.play.push((voice, id, volume));
        }
    }
    fn am(x: i32, id: u32, last: i32) -> PositionalSample {
        PositionalSample {
            pos: [x, 0, 0],
            id,
            last,
        }
    }

    fn comp(x: i32) -> i32 {
        lm24_data::car_sim::normalize([x, 0, 0]).0
    }

    #[test]
    fn range_strictly_less() {
        let x = (40_000..50_000).find(|&x| comp(x) >= SOUND_RANGE).unwrap();
        let mut v = [am(x - 1, 1, 0), am(x, 2, 0), am(50_000, 3, 0)];
        let mut d = Duplo::default();
        update_samples(&mut v, [0; 3], false, &mut d);
        assert_eq!(d.play, vec![(0, 1, 0x3e80)]);
        assert_eq!(
            (v[0].last, v[1].last, v[2].last),
            (comp(x - 1), comp(x), comp(50_000))
        );
    }

    #[test]
    fn first_measurement_without_doppler() {
        let mut v = [am(100, 1, 0)];
        let mut d = Duplo::default();
        update_samples(&mut v, [0; 3], false, &mut d);
        assert_eq!(v[0].last, comp(100));
        assert_eq!(d.pos[0].2, 0);
    }

    #[test]
    fn doppler_with_sign() {
        let mut d = Duplo::default();
        let mut v = [am(90, 1, 100)];
        update_samples(&mut v, [0; 3], false, &mut d);
        let mut w = [am(110, 1, 100)];
        update_samples(&mut w, [0; 3], false, &mut d);
        assert_eq!(d.pos[0].2, comp(90) - 100);
        assert_eq!(d.pos[1].2, comp(110) - 100);
    }

    #[test]
    fn listener_moved_zeros_delta() {
        let mut v = [am(90, 1, 100)];
        let mut d = Duplo::default();
        update_samples(&mut v, [0; 3], true, &mut d);
        assert_eq!(d.pos[0].2, 0);
        assert_eq!(v[0].last, comp(90));
    }

    #[test]
    fn voice_is_index_and_record_position() {
        let mut v = [am(10, 7, 0), am(20, 8, 0), am(30, 9, 0)];
        let mut d = Duplo::default();
        update_samples(&mut v, [5, 0, 0], false, &mut d);
        assert_eq!(d.play, vec![(0, 7, 0x3e80), (1, 8, 0x3e80), (2, 9, 0x3e80)]);
        assert_eq!(d.pos[1].1, [20, 0, 0]);
    }

    #[test]
    fn empty_not_flame() {
        let mut d = Duplo::default();
        update_samples(&mut [], [0; 3], false, &mut d);
        assert!(d.pos.is_empty() && d.play.is_empty());
    }

    #[test]
    fn ls_whole_to_in_first_not_digit() {
        assert_eq!(ls_whole("-413876"), Some(-413876));
        assert_eq!(ls_whole("2512\u{fffd}CAMERAFIXED"), Some(2512));
        assert_eq!(ls_whole("CAMERA"), None);
    }

    #[test]
    fn track_emitters_are_pointsound() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            eprintln!("NOTE: game installation not found; test skipped.");
            return;
        }
        let data = lm24_core::game_dir::data_dir(&root);
        let ls = lm24_data::ls::LevelScript::open(&data.join("track02").join("track02.ls"))
            .expect("track02.ls");
        let e = ls_emitters(&ls);
        assert_eq!(e.len(), 16);
        assert_eq!(e.iter().filter(|a| a.id == 50).count(), 15);
        assert_eq!(e.iter().filter(|a| a.id == 40).count(), 1);
        assert!(e.iter().all(|a| a.last == 0));
        for n in ["track06", "track08"] {
            let ls = lm24_data::ls::LevelScript::open(&data.join(n).join(format!("{n}.ls")))
                .expect("ls");
            assert_eq!(ls_emitters(&ls).len(), 28, "{n}");
        }
    }
}

// The interpolation of the fog and the rain (FUN_0048f9c0, 0x48f9c0)

/// A weather condition: +1 fog, +4 distance, +8/a/c colour, +0x10 density.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub rain: bool,
    pub fog: bool,
    pub lightning: bool,
    pub distance: f32,
    pub color: [u8; 3],
    pub density: i32,
}

/// The weather state used by the interpolation.
#[derive(Clone, Debug, Default)]
pub struct Weather {
    pub conditions: Vec<Condition>,
    pub current: usize,
    pub next: Option<usize>,
    /// 0xa281b0: duration of the transition (s).
    pub clock: i32,
    /// 0x6fe180: start of the transition (s).
    pub mark: i32,
    /// 0x6fd974/975/976: copy of the fog colour at the start of the transition.
    pub initial_color: [u8; 3],
    /// 0xa281b8: `weights[current][i]`, percentages.
    pub weights: Vec<Vec<u32>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorAndDistance {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Interpolation {
    /// 0x706260.
    pub density: i32,
    pub fog: Option<ColorAndDistance>,
    /// Only when `fog` is `Some`.
    pub distance: Option<f32>,
}

/// `SetFogDistance` (a call to the graphics engine).
pub trait FogDistance {
    fn set_distance(&mut self, d: f32);
}

impl Weather {
    /// Once per frame. `f` is not limited to 0..1; truncation towards zero (not `round`); the
    /// colour starts from the copy.
    pub fn interpolate_with(&mut self, hour: i32, d: &mut dyn FogDistance) -> Interpolation {
        let a = self.conditions[self.current].clone();
        let Some(si) = self.next else {
            return Interpolation {
                density: a.density,
                fog: None,
                distance: None,
            };
        };
        let s = &self.conditions[si];
        let f = (hour - self.mark) as f32 / self.clock as f32;
        let density = (f * (s.density - a.density) as f32) as i32 + a.density;
        if !(a.fog && s.fog) {
            return Interpolation {
                density,
                fog: None,
                distance: None,
            };
        }
        let channel = |i: usize| {
            let delta = s.color[i] as i32 - a.color[i] as i32;
            (self.initial_color[i] as i32 + (f * delta as f32) as i32) as u8
        };
        let color = ColorAndDistance {
            r: channel(0),
            g: channel(1),
            b: channel(2),
        };
        let dist = f * (s.distance - a.distance) + a.distance;
        d.set_distance(dist);
        Interpolation {
            density,
            fog: Some(color),
            distance: Some(dist),
        }
    }
}

#[cfg(test)]
mod tests_fr03 {
    use super::*;

    struct Reg(Vec<f32>);
    impl FogDistance for Reg {
        fn set_distance(&mut self, d: f32) {
            self.0.push(d);
        }
    }

    fn cond(neb: bool, dens: i32, color: [u8; 3], dist: f32) -> Condition {
        Condition {
            rain: false,
            fog: neb,
            lightning: false,
            distance: dist,
            color,
            density: dens,
        }
    }

    fn weather(b: Condition) -> Weather {
        Weather {
            conditions: vec![cond(true, 100, [10, 20, 30], 1000.0), b],
            current: 0,
            next: Some(1),
            clock: 60,
            mark: 0,
            initial_color: [10, 20, 30],
            weights: vec![],
        }
    }

    fn pattern() -> Weather {
        weather(cond(true, 200, [40, 60, 80], 2000.0))
    }

    #[test]
    fn brief_table() {
        let lines = [
            (0, 100, [10, 20, 30], 1000.0),
            (15, 125, [17, 30, 42], 1250.0),
            (30, 150, [25, 40, 55], 1500.0),
            (45, 175, [32, 50, 67], 1750.0),
            (60, 200, [40, 60, 80], 2000.0),
        ];
        for (h, dens, c, dist) in lines {
            let r = pattern().interpolate_with(h, &mut Reg(vec![]));
            assert_eq!(r.density, dens, "hour {h}");
            let n = r.fog.unwrap();
            assert_eq!([n.r, n.g, n.b], c, "hour {h}");
            assert_eq!(r.distance, Some(dist), "hour {h}");
        }
    }

    #[test]
    fn truncate_never_rounds() {
        for (delta, expected) in [(10i32, 2i32), (11, 2), (12, 3)] {
            let mut c = weather(cond(true, 100 + delta, [10 + delta as u8, 20, 30], 1000.0));
            c.clock = 4;
            let r = c.interpolate_with(1, &mut Reg(vec![]));
            assert_eq!(r.density, 100 + expected);
            assert_eq!(r.fog.unwrap().r, 10 + expected as u8);
        }
    }

    #[test]
    fn without_fog_in_next_only_density() {
        let mut c = weather(cond(false, 200, [40, 60, 80], 2000.0));
        let mut reg = Reg(vec![]);
        let r = c.interpolate_with(30, &mut reg);
        assert_eq!(r.density, 150);
        assert_eq!(r.fog, None);
        assert_eq!(r.distance, None);
        assert!(reg.0.is_empty());
    }

    #[test]
    fn without_fog_in_current_only_density() {
        let mut c = pattern();
        c.conditions[0].fog = false;
        let r = c.interpolate_with(30, &mut Reg(vec![]));
        assert_eq!(r.density, 150);
        assert_eq!(r.fog, None);
    }

    #[test]
    fn do_not_accumulate_copy_part() {
        let mut c = pattern();
        let a = c.interpolate_with(15, &mut Reg(vec![]));
        let b = c.interpolate_with(15, &mut Reg(vec![]));
        assert_eq!(a, b);
    }

    #[test]
    fn distance_call_one_time_per_frame() {
        let mut c = pattern();
        let mut reg = Reg(vec![]);
        c.interpolate_with(30, &mut reg);
        assert_eq!(reg.0, vec![1500.0]);
    }

    #[test]
    fn f_is_not_limited() {
        let r = pattern().interpolate_with(120, &mut Reg(vec![])); // f = 2
        assert_eq!(r.density, 300);
    }
}

// The weather change (FUN_0048f5c0, 0x48f5c0)

/// The game's `RandBelow(n)` (0..n-1).
pub trait Random {
    fn below(&mut self, n: u32) -> u32;
}

/// Outputs of the change: printf, `ComPlay`, `SetFogMode`, `SetFogDistance`.
pub trait PlayingVoice {
    fn notice(&mut self, text: &str);
    fn with_play(&mut self, code: u8);
    fn fog_mode(&mut self, on: bool);
    fn fog_distance(&mut self, d: f32);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deltas {
    /// next - current, per channel, signed.
    pub color: [i32; 3],
    pub distance: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeatherOutput {
    pub rain: bool,
    pub density: i32,
    /// 0xa281e0.
    pub delta_density: i32,
    /// 0x6eae14, 0..3.
    pub bucket: u8,
    pub fog: Option<ColorAndDistance>,
    pub distance: Option<f32>,
    /// Only if the next one also has fog.
    pub deltas: Option<Deltas>,
    /// 0x6fe1de.
    pub lightning: bool,
    /// 0xba..0xbe.
    pub commentary: Option<u8>,
}

fn transition_commentary(cur: &Condition, next: &Condition) -> Option<u8> {
    match (cur.rain, next.rain) {
        (false, false) => None,
        (false, true) => Some(0xba),
        (true, false) => Some(0xbb),
        (true, true) => {
            let d = next.density;
            if d < cur.density {
                if d < 200 {
                    Some(0xbd)
                } else if d < 250 {
                    Some(0xbc)
                } else {
                    None
                }
            } else if d > 600 {
                Some(0xbe)
            } else {
                None
            }
        }
    }
}

impl Weather {
    /// In the original's order: the commentary BEFORE `current = next`, the choice of the next one
    /// AFTER.
    pub fn swap(&mut self, rng: &mut dyn Random, voice: &mut dyn PlayingVoice) -> WeatherOutput {
        voice.notice("changing weather\n");
        let mut commentary = None;
        if let Some(si) = self.next {
            commentary = transition_commentary(&self.conditions[self.current], &self.conditions[si]);
            if let Some(c) = commentary {
                voice.with_play(c);
            }
            self.current = si;
        }

        let r = rng.below(100);
        let mut acc = 0;
        let mut chosen = self.conditions.len() - 1;
        for (i, p) in self.weights[self.current]
            .iter()
            .enumerate()
            .take(self.conditions.len())
        {
            acc += p;
            if acc > r {
                chosen = i;
                break;
            }
        }
        self.next = Some(chosen);

        let a = self.conditions[self.current].clone();
        let s = self.conditions[chosen].clone();
        let bucket = if a.density < 201 {
            0
        } else if a.density < 251 {
            1
        } else if a.density < 601 {
            2
        } else {
            3
        };
        let mut out = WeatherOutput {
            rain: a.rain,
            density: a.density,
            delta_density: s.density - a.density,
            bucket,
            fog: None,
            distance: None,
            deltas: None,
            lightning: a.lightning,
            commentary,
        };
        if !a.fog {
            voice.fog_mode(false);
        } else {
            voice.fog_mode(true);
            self.initial_color = a.color;
            voice.fog_distance(a.distance);
            out.fog = Some(ColorAndDistance {
                r: a.color[0],
                g: a.color[1],
                b: a.color[2],
            });
            out.distance = Some(a.distance);
            if s.fog {
                out.deltas = Some(Deltas {
                    color: [0, 1, 2].map(|i| s.color[i] as i32 - a.color[i] as i32),
                    distance: (s.distance - a.distance) as i32,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests_fr02 {
    use super::*;

    struct Rng(u32);
    impl Random for Rng {
        fn below(&mut self, n: u32) -> u32 {
            assert_eq!(n, 100);
            self.0
        }
    }

    #[derive(Default)]
    struct V {
        notices: Vec<String>,
        codes: Vec<u8>,
        modes: Vec<bool>,
        dists: Vec<f32>,
    }
    impl PlayingVoice for V {
        fn notice(&mut self, t: &str) {
            self.notices.push(t.to_string());
        }
        fn with_play(&mut self, c: u8) {
            self.codes.push(c);
        }
        fn fog_mode(&mut self, l: bool) {
            self.modes.push(l);
        }
        fn fog_distance(&mut self, d: f32) {
            self.dists.push(d);
        }
    }

    fn c(rain: bool, dens: i32, neb: bool, color: [u8; 3], dist: f32, rel: bool) -> Condition {
        Condition {
            rain,
            fog: neb,
            lightning: rel,
            distance: dist,
            color,
            density: dens,
        }
    }

    fn base() -> Weather {
        Weather {
            conditions: vec![
                c(false, 100, true, [10, 20, 30], 1000.0, false),
                c(false, 100, true, [40, 15, 30], 800.0, true),
                c(false, 100, false, [0; 3], 0.0, false),
            ],
            weights: vec![vec![50, 30, 20], vec![40, 40, 20], vec![10, 10, 80]],
            current: 0,
            next: None,
            clock: 60,
            mark: 7,
            initial_color: [0; 3],
        }
    }

    fn choose(current: usize, r: u32) -> usize {
        let mut cl = base();
        cl.current = current;
        cl.swap(&mut Rng(r), &mut V::default());
        cl.next.unwrap()
    }

    #[test]
    fn choice_by_accumulated_weights() {
        for (r, e) in [(0, 0), (49, 0), (50, 1), (79, 1), (80, 2), (99, 2)] {
            assert_eq!(choose(0, r), e, "current 0, r {r}");
        }
        assert_eq!(choose(1, 79), 1);
        assert_eq!(choose(1, 80), 2);
    }

    #[test]
    fn without_complete_sum_stays_last() {
        let mut cl = base();
        cl.weights[0] = vec![10, 10, 10];
        cl.swap(&mut Rng(99), &mut V::default());
        assert_eq!(cl.next, Some(2));
    }

    fn comment(a: (bool, i32), b: (bool, i32)) -> Option<u8> {
        let mut cl = base();
        cl.conditions[0] = c(a.0, a.1, false, [0; 3], 0.0, false);
        cl.conditions[1] = c(b.0, b.1, false, [0; 3], 0.0, false);
        cl.next = Some(1);
        let mut v = V::default();
        let o = cl.swap(&mut Rng(0), &mut v);
        assert_eq!(v.codes.first().copied(), o.commentary);
        o.commentary
    }

    #[test]
    fn commentary_check() {
        assert_eq!(comment((false, 300), (true, 300)), Some(0xba));
        assert_eq!(comment((true, 300), (false, 300)), Some(0xbb));
        assert_eq!(comment((true, 300), (true, 150)), Some(0xbd));
        assert_eq!(comment((true, 300), (true, 220)), Some(0xbc));
        assert_eq!(comment((true, 300), (true, 250)), None);
        assert_eq!(comment((true, 300), (true, 700)), Some(0xbe));
        assert_eq!(comment((true, 300), (true, 600)), None);
        assert_eq!(comment((false, 300), (false, 700)), None);
    }

    #[test]
    fn bucket_with_strict_thresholds() {
        for (d, b) in [(200, 0), (201, 1), (250, 1), (251, 2), (600, 2), (601, 3)] {
            let mut cl = base();
            cl.conditions[0].density = d;
            let o = cl.swap(&mut Rng(0), &mut V::default());
            assert_eq!(o.bucket, b, "density {d}");
        }
    }

    #[test]
    fn fog_and_deltas_with_sign() {
        let mut cl = base();
        let mut v = V::default();
        let o = cl.swap(&mut Rng(50), &mut v); // 0 -> 1
        assert_eq!(v.modes, vec![true]);
        assert_eq!(v.dists, vec![1000.0]);
        assert_eq!(
            o.fog,
            Some(ColorAndDistance {
                r: 10,
                g: 20,
                b: 30
            })
        );
        assert_eq!(cl.initial_color, [10, 20, 30]);
        assert_eq!(
            o.deltas,
            Some(Deltas {
                color: [30, -5, 0],
                distance: -200
            })
        );
    }

    #[test]
    fn without_fog_mode_zero_is_without_distance() {
        let mut cl = base();
        cl.current = 2;
        let mut v = V::default();
        let o = cl.swap(&mut Rng(0), &mut v);
        assert_eq!(v.modes, vec![false]);
        assert!(v.dists.is_empty());
        assert_eq!((o.fog, o.distance, o.deltas), (None, None, None));
    }

    #[test]
    fn next_without_fog_has_no_deltas() {
        let mut cl = base();
        let o = cl.swap(&mut Rng(80), &mut V::default()); // 0 -> 2
        assert!(o.fog.is_some());
        assert_eq!(o.deltas, None);
    }

    #[test]
    fn order_old_next_commentary_by_new_line() {
        let mut cl = base();
        cl.conditions[1].rain = true;
        cl.next = Some(1);
        let mut v = V::default();
        let o = cl.swap(&mut Rng(45), &mut v);
        assert_eq!(o.commentary, Some(0xba));
        assert_eq!(cl.current, 1);
        assert_eq!(cl.next, Some(1));
        assert!(o.rain);
        assert_eq!(v.notices, vec!["changing weather\n"]);
        assert_eq!(cl.mark, 7);
    }

    #[test]
    fn lightning_follows_current_condition() {
        let mut cl = base();
        cl.next = Some(1);
        assert!(cl.swap(&mut Rng(0), &mut V::default()).lightning);
        let mut cl = base();
        cl.current = 1;
        cl.next = Some(0);
        assert!(!cl.swap(&mut Rng(0), &mut V::default()).lightning);
    }
}

// The «continue?» of the Time Attack (FUN_004026e0, `ArdDisplay.CheckPlayerContinue`).

/// `0x4a1804` → `0x70d110`: the title.
pub const TEXT_RUN_OTHER_TIME: &str = "#RACE AGAIN?|COURIR A NOUVEAU ?|LETZTES RENNEN NOCH EINMAL?|\u{bf}REPETIR CARRERA?|REPLAY ULT. CORSA?|CORRER NOVAMENTE?";
/// `0x4a0780` → `0x70f610`: the 1st option (page 0, race again).
pub const SIM_TEXT: &str = "#YES|OUI|JA|S\u{cd}|S\u{cc}|SIM";
/// `0x4a0798` → `0x70c610`: the 2nd option (page 1, exit).
pub const TEXT_NO: &str = "#NO|NON|NEIN|NO|NO|N\u{c3}O";

impl DebugText {
    /// The three texts of the «continue?» in the language (`DAT_006c9fc8`) and the choice
    /// `DAT_004a929c`.
    pub fn of_continue(language: u8, choice: u8) -> Self {
        let l = |t: &str| crate::pause_menu::language_section(t, language).replace('#', "");
        Self {
            lines: [l(TEXT_RUN_OTHER_TIME), l(SIM_TEXT), l(TEXT_NO)],
            page: choice,
        }
    }
}

/// The three formatted buffers (0x70d110/0x70f610/0x70c610) and the page (0x4a929c).
pub struct DebugText {
    pub lines: [String; 3],
    pub page: u8,
}

pub trait Debug {
    /// GfxSetZBufferMode(mode).
    fn zbuffer(&mut self, mode: u32);
    /// FUN_0040a2a0: a panel with the colour scheme `id` (0x29/0x2a/0x2b).
    fn panel(&mut self, id: u16, x: i32, y: i32, w: i32, h: i32);
    /// `None` = centred on the screen (FUN_0048f340); `Some(c)` = centred at `c` (FUN_0048f420).
    fn text(&mut self, center: Option<i32>, y: i32, s: &str);
}

/// `center` = DAT_006c9f8c (width/2). It does not restore the z-buffer (neither does the original).
pub fn draw_debug(d: &DebugText, center: i32, output: &mut dyn Debug) {
    let x = center - 150;
    output.zbuffer(0);
    output.panel(0x2b, x, 195, 300, 30);
    output.text(None, 201, &d.lines[0]);
    if d.page == 0 {
        output.panel(0x2a, x, 225, 300, 30);
        output.panel(0x29, x, 255, 300, 30);
        output.text(Some(center + 1), 232, &d.lines[1]);
        output.text(None, 261, &d.lines[2]);
    } else {
        output.panel(0x29, x, 225, 300, 30);
        output.panel(0x2a, x, 255, 300, 30);
        output.text(None, 231, &d.lines[1]);
        output.text(Some(center + 1), 262, &d.lines[2]);
    }
}

#[cfg(test)]
mod tests_fr06 {
    use super::*;

    #[derive(Debug, PartialEq)]
    enum C {
        Z(u32),
        P(u16, i32, i32, i32, i32),
        T(Option<i32>, i32, String),
    }
    #[derive(Default)]
    struct R(Vec<C>);
    impl Debug for R {
        fn zbuffer(&mut self, m: u32) {
            self.0.push(C::Z(m));
        }
        fn panel(&mut self, id: u16, x: i32, y: i32, w: i32, h: i32) {
            self.0.push(C::P(id, x, y, w, h));
        }
        fn text(&mut self, c: Option<i32>, y: i32, s: &str) {
            self.0.push(C::T(c, y, s.to_string()));
        }
    }
    fn run(page: u8, center: i32) -> Vec<C> {
        let d = DebugText {
            lines: ["a".into(), "b".into(), "c".into()],
            page,
        };
        let mut r = R::default();
        draw_debug(&d, center, &mut r);
        r.0
    }
    fn t(c: Option<i32>, y: i32, s: &str) -> C {
        C::T(c, y, s.to_string())
    }

    #[test]
    fn texts_of_continue_are_from_exe() {
        let t = DebugText::of_continue(0, 1);
        assert_eq!(t.lines, ["RACE AGAIN?".to_string(), "YES".into(), "NO".into()]);
        assert_eq!(t.page, 1);
        let pt = DebugText::of_continue(5, 0);
        assert_eq!(pt.lines[2], "N\u{c3}O");
    }

    #[test]
    fn complete_page0_order() {
        assert_eq!(
            run(0, 320),
            vec![
                C::Z(0),
                C::P(0x2b, 170, 195, 300, 30),
                t(None, 201, "a"),
                C::P(0x2a, 170, 225, 300, 30),
                C::P(0x29, 170, 255, 300, 30),
                t(Some(321), 232, "b"),
                t(None, 261, "c"),
            ]
        );
    }

    #[test]
    fn color_page0_and_texts() {
        let v = run(0, 320);
        assert_eq!(v[3], C::P(0x2a, 170, 225, 300, 30));
        assert_eq!(v[4], C::P(0x29, 170, 255, 300, 30));
        assert_eq!(v[5], t(Some(321), 232, "b"));
        assert_eq!(v[6], t(None, 261, "c"));
    }

    #[test]
    fn color_page1_and_texts() {
        assert_eq!(
            run(1, 320),
            vec![
                C::Z(0),
                C::P(0x2b, 170, 195, 300, 30),
                t(None, 201, "a"),
                C::P(0x29, 170, 225, 300, 30),
                C::P(0x2a, 170, 255, 300, 30),
                t(None, 231, "b"),
                t(Some(321), 262, "c"),
            ]
        );
    }

    #[test]
    fn right_line_swap() {
        let right = |v: &Vec<C>| -> Vec<String> {
            v.iter()
                .filter_map(|c| match c {
                    C::T(Some(_), _, s) => Some(s.clone()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(right(&run(0, 320)), vec!["b".to_string()]);
        assert_eq!(right(&run(1, 320)), vec!["c".to_string()]);
    }

    #[test]
    fn first_zbuffer_is_without_restore() {
        for p in [0, 1] {
            let v = run(p, 320);
            assert_eq!(v[0], C::Z(0));
            assert_eq!(v.iter().filter(|c| matches!(c, C::Z(_))).count(), 1);
        }
    }

    #[test]
    fn center_400() {
        let v = run(0, 400);
        assert_eq!(v[1], C::P(0x2b, 250, 195, 300, 30));
        assert_eq!(v[5], t(Some(401), 232, "b"));
    }
}

// The camera per frame (FUN_0040ee90, 0x40ee90).

/// 0x1000 = 1.0 (Q12) in the matrices of i16 axes: `SAR 0xc` at 0x40ee90.
const AXIS_SCALE: u32 = 12;
const ONE: i64 = 0x1000;

pub struct CarInCamera {
    pub index: u8,        // +0x14
    pub pos: [i32; 3],
    pub axes: [i16; 9],
    pub body: [i32; 3],
    pub wheels: (i16, i16),
    pub off_a: [i32; 3],   // +0x2054/58/5c
    pub off_b: [i32; 3],   // +0x2060/64/68
    pub variant: bool,    // +0x2650 != 0
}

pub struct CameraState {
    pub car_state: u8,
    pub flags: u32,
    pub open_menu: bool,
    pub pull: u8,
    pub finished: bool,
    pub kind: i32,
    pub car: CarInCamera,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Camera {
    pub pos: [i32; 3],
    pub axes: [i16; 9],
    pub published: [i32; 3],
    /// 0x4a9330 / 0x4a8080 (only in the attract branch).
    pub pull_index: Option<u8>,
    pub distance: Option<f32>,
}

pub trait ExternalCameras {
    /// FUN_00402850 (the attract camera).
    fn pull(&mut self) -> ([i32; 3], [i16; 9]);
    /// FUN_0040f360 (ViewCarCamera), with 0x6ee074 = distance.
    fn wait(&mut self, distance: f32) -> ([i32; 3], [i16; 9]);
}

fn rotate(m: &[i16; 9], o: [i32; 3]) -> [i32; 3] {
    let mut r = [0; 3];
    for (i, v) in r.iter_mut().enumerate() {
        let s: i64 = (0..3).map(|j| m[i * 3 + j] as i64 * o[j] as i64).sum();
        *v = (s >> AXIS_SCALE) as i32;
    }
    r
}

fn norm(v: [i64; 3]) -> i64 {
    ((v.iter().map(|x| x * x).sum::<i64>()) as f64)
        .sqrt()
        .round() as i64
}

fn normalize(v: [i64; 3]) -> [i64; 3] {
    let n = norm(v);
    if n == 0 {
        return [ONE, 0, 0];
    }
    [0, 1, 2].map(|i| (v[i] * ONE + n / 2).div_euclid(n))
}

fn cross(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    // each product truncated with >>12 per term, as in 0x452a30
    [
        ((a[1] * b[2]) >> 12) - ((a[2] * b[1]) >> 12),
        ((a[2] * b[0]) >> 12) - ((a[0] * b[2]) >> 12),
        ((a[0] * b[1]) >> 12) - ((a[1] * b[0]) >> 12),
    ]
}

/// FUN_00452a30: makes 3 Q12 axes orthogonal again (only if some length is outside 0x1000+-4 or the
/// determinant is off).
pub fn reorthogonalize(m: &mut [i16; 9]) {
    let ax = |m: &[i16; 9], k: usize| [0, 1, 2].map(|j| m[k * 3 + j] as i64);
    let (a0, a1, a2) = (ax(m, 0), ax(m, 1), ax(m, 2));
    let norms_ok = [a0, a1, a2].iter().all(|a| (norm(*a) - ONE).abs() <= 4);
    if norms_ok {
        let c = cross(a1, a2);
        let det: i64 = (0..3).map(|j| (a0[j] * c[j]) >> 12).sum();
        if (det - ONE).abs() <= 4 {
            return;
        }
    }
    let n0 = cross(a1, a2);
    let n1 = cross(a2, n0);
    let end = [normalize(n0), normalize(n1), normalize(a2)];
    for (k, v) in end.iter().enumerate() {
        for j in 0..3 {
            m[k * 3 + j] = v[j] as i16;
        }
    }
}

/// 0x4b03b0 = 0x4e2 (immediate at 0x4202f3): the y bias of the cockpit eye.
const VIES_COCKPIT_Y: i32 = 0x4e2;

/// The vectors `car+0x2054..5c` (`CAMPOS2`) and `0x2060..68` (`CAMPOS3`) come from the `CAR` block
/// of the car in the `.ls`.
pub fn camera_location_position(
    axes: &[i16; 9],
    pos_car: [i32; 3],
    off_a: [i32; 3],
    off_b: [i32; 3],
    behind: bool,
) -> [i32; 3] {
    let d = rotate(axes, if behind { off_b } else { off_a });
    [
        d[0] + (pos_car[0] >> 6),
        d[1] + (pos_car[1] >> 6),
        d[2] + (pos_car[2] >> 6),
    ]
}

/// The axes of view 1 (`FUN_0040ee90` `0x40f154`/`0x40f2a0`): the car matrix by columns; looking
/// back, mirrored.
pub fn view_1_axes(m: &[i16; 9], behind: bool) -> [i16; 9] {
    let mut ev = [m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]];
    if !behind {
        for k in [0usize, 1, 2, 6, 7, 8] {
            ev[k] = ev[k].wrapping_neg();
        }
    }
    ev
}

/// View 1 (`car+0x26e4 == 1`, `FUN_0040ee90`): the eye fixed to the car at `CAMPOS2`
/// (`+0x2054..5c`) or `CAMPOS3` when looking back.
pub fn view_1_camera(
    axes: &[i16; 9],
    pos_car: [i32; 3],
    off_a: [i32; 3],
    off_b: [i32; 3],
    behind: bool,
) -> ([i32; 3], [i16; 9]) {
    (
        camera_location_position(axes, pos_car, off_a, off_b, behind),
        view_1_axes(axes, behind),
    )
}

/// `FUN_00452f40`: the rotation around X by `a` (table of 4096): `[1,0,0, 0,c,s, 0,−s,c]`.
fn rotation_x(a: i32) -> [i16; 9] {
    let s = lm24_data::cos::sin_exact_q12((a & 0xfff) as usize);
    let c = lm24_data::cos::sin_exact_q12((((a & 0xfff) + 0x400) & 0xfff) as usize);
    [0x1000, 0, 0, 0, c, s, 0, s.wrapping_neg(), c]
}

/// View 2 (`car+0x26e4 == 2`): the chase runs in full (`FUN_0040f360`) and the final block replaces
/// the eye and the axes by those of the car.
pub fn view_2_camera(
    axes: &[i16; 9],
    pos_car: [i32; 3],
    cab: [i16; 3],
    base_pitch: i32,
    behind: bool,
) -> ([i32; 3], [i16; 9]) {
    let m = axes;
    let sign = [m[0].wrapping_neg(), m[1], m[2].wrapping_neg(), m[3].wrapping_neg(), m[4],
        m[5].wrapping_neg(), m[6].wrapping_neg(), m[7], m[8].wrapping_neg()];
    let middle = base_pitch >> 1;
    let r = rotation_x(if behind { middle } else { -middle });
    let p = mat_mul_q12(&sign, &r);
    let mut ev = [p[0], p[3], p[6], p[1], p[4], p[7], p[2], p[5], p[8]];
    let v = [0, i32::from(cab[1].wrapping_sub(100)), i32::from(cab[2])];
    let d = rotate(m, v);
    let eye = [0, 1, 2].map(|i| (pos_car[i] >> 6) + d[i]);
    if behind {
        for k in [0usize, 1, 2, 6, 7, 8] {
            ev[k] = ev[k].wrapping_neg();
        }
    }
    (eye, ev)
}

#[cfg(test)]
mod seen_tests {
    use super::*;

    const I: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    #[test]
    fn view_1_uses_fields2_or_fields3() {
        let (eye, ev) = view_1_camera(&I, [64 * 10, 0, 0], [1, 2, 3], [4, 5, 6], false);
        assert_eq!(eye, [11, 2, 3]);
        assert_eq!(ev, [-0x1000, 0, 0, 0, 0x1000, 0, 0, 0, -0x1000]);
        let (eye, ev) = view_1_camera(&I, [64 * 10, 0, 0], [1, 2, 3], [4, 5, 6], true);
        assert_eq!(eye, [14, 5, 6]);
        assert_eq!(ev, I);
    }

    #[test]
    fn view_2_puts_eye_in_car() {
        let (eye, ev) = view_2_camera(&I, [64 * 10, 64 * 20, 64 * 30], [0, 300, 50], 0, false);
        assert_eq!(eye, [10, 220, 80]);
        assert_eq!(ev, [-0x1000, 0, 0, 0, 0x1000, 0, 0, 0, -0x1000]);
        let (_, behind) = view_2_camera(&I, [0; 3], [0, 300, 50], 0, true);
        assert_eq!(behind, I);
        let (_, p) = view_2_camera(&I, [0; 3], [0, 300, 50], 142, false);
        assert!(p[5] != 0 && p[7] != 0);
    }

    #[test]
    fn view_wheel_0_1_2() {
        use crate::simulation::next_view;
        assert_eq!(next_view(0), 1);
        assert_eq!(next_view(1), 2);
        assert_eq!(next_view(2), 0);
    }

    #[test]
    fn view_only_swap_in_flank_is_with_camera_in_player() {
        use crate::simulation::view_request;
        assert!(view_request(true, false, true));
        assert!(!view_request(true, true, true), "key held");
        assert!(!view_request(true, false, false), "repeated on another car");
        assert!(!view_request(false, false, true));
    }
}

#[cfg(test)]
mod test_camera_offset {
    use super::camera_location_position;

    #[test]
    fn reader_chooses_off_by_variant() {
        let id = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        let (a, b) = ([10, 20, 30], [1, 2, 3]);
        let pos = [64 * 5, -64, 128];
        assert_eq!(camera_location_position(&id, pos, a, b, false), [15, 19, 32]);
        assert_eq!(camera_location_position(&id, pos, a, b, true), [6, 1, 5]);
    }
}

pub fn update_camera(e: &CameraState, x: &mut dyn ExternalCameras) -> Camera {
    let c = &e.car;
    let cockpit = (e.flags & 0x40) != 0 && (e.flags & 0x80) == 0 && e.open_menu;
    let mut r = Camera::default();
    if cockpit {
        // SAR on 16 bits (rounds towards -inf)
        let h = (c.wheels.0.wrapping_add(c.wheels.1) >> 1) as i64;
        for i in 0..3 {
            r.pos[i] = ((c.axes[i * 3 + 2] as i64 * h) >> AXIS_SCALE) as i32 + c.body[i];
        }
        // the block built at 0x40ef5a: axis0 = column 0, axis1 = column 2, axis2 = up
        let m = &c.axes;
        r.axes = [m[0], m[3], m[6], m[2], m[5], m[8], 0, 0x1000, 0];
        reorthogonalize(&mut r.axes);
        // 0x40ef2f: the bias +0x4e2 (1250) only in y, only in the cockpit (writer 0x4202f8).
        r.pos[1] += VIES_COCKPIT_Y;
        // 0x40eff7 jumps to the epilogue: the cockpit never calls 0x4129f0.
        r.published = r.pos;
        return r;
    }
    if e.pull != 0 || e.car_state == 3 || e.finished || e.kind == 1 || e.kind == 2 {
        r.pull_index = Some(c.index);
        let (p, m) = x.pull();
        r.pos = p;
        r.axes = m;
    } else if e.car_state == 1 {
        let o = if c.variant { c.off_b } else { c.off_a };
        let d = rotate(&c.axes, o);
        for i in 0..3 {
            r.pos[i] = c.pos[i] + d[i];
        }
        // 0x40f154 / 0x40f2a0: the block is the car matrix by COLUMNS (transposed).
        let m = &c.axes;
        let mut ev = [m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]];
        if !c.variant {
            for k in [0usize, 1, 2, 6, 7, 8] {
                ev[k] = ev[k].wrapping_neg();
            }
        }
        r.axes = ev;
    } else {
        r.distance = Some(e.distance);
        let (p, m) = x.wait(e.distance);
        r.pos = p;
        r.axes = m;
    }
    r.published = r.pos;
    r
}

#[cfg(test)]
mod tests_fr07 {
    use super::*;

    const I: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    #[derive(Default)]
    struct X {
        atr: u32,
        esp: Vec<f32>,
    }
    impl ExternalCameras for X {
        fn pull(&mut self) -> ([i32; 3], [i16; 9]) {
            self.atr += 1;
            ([7, 8, 9], [5; 9])
        }
        fn wait(&mut self, d: f32) -> ([i32; 3], [i16; 9]) {
            self.esp.push(d);
            ([1, 2, 3], [6; 9])
        }
    }
    fn state() -> CameraState {
        CameraState {
            car_state: 1,
            flags: 0,
            open_menu: true,
            pull: 0,
            finished: false,
            kind: 0,
            car: CarInCamera {
                index: 4,
                pos: [100, 200, 300],
                axes: I,
                body: [1000, 2000, 3000],
                wheels: (90, 110),
                off_a: [10, 20, 30],
                off_b: [1, 2, 3],
                variant: false,
            },
            distance: 819.2,
        }
    }

    #[test]
    fn cockpit_h_above_body() {
        let mut e = state();
        e.flags = 0x40;
        let c = update_camera(&e, &mut X::default());
        assert_eq!(c.pos, [1000, 2000 + 1250, 3100]);
        assert_eq!(c.published, c.pos);
        assert_eq!(c.axes, [-0x1000, 0, 0, 0, 0, 0x1000, 0, 0x1000, 0]);
    }
    #[test]
    fn chase_and_denied_axes() {
        let c = update_camera(&state(), &mut X::default());
        assert_eq!(c.pos, [110, 220, 330]);
        assert_eq!(c.axes[0], -0x1000);
        assert_eq!(c.axes[1], 0);
        assert_eq!(c.published, c.pos);
    }
    #[test]
    fn scale_q12_is_not_q14() {
        let mut e = state();
        e.car.axes[0] = 0x2000;
        assert_eq!(update_camera(&e, &mut X::default()).pos[0], 100 + 20);
    }
    #[test]
    fn wheel_h_rounds_to_minus_infinite() {
        let mut e = state();
        e.flags = 0x40;
        e.car.wheels = (-3, 0);
        assert_eq!(update_camera(&e, &mut X::default()).pos[2], 3000 - 2);
    }
    #[test]
    fn chase_denies_only_six_components() {
        let mut e = state();
        e.car.axes = [1, 2, 3, 4, 5, 6, 7, 8, 9];
        let c = update_camera(&e, &mut X::default());
        assert_eq!(c.axes, [-1, -4, -7, 2, 5, 8, -3, -6, -9]);
    }
    #[test]
    fn variant_copy_columns_without_deny() {
        let mut e = state();
        e.car.variant = true;
        e.car.axes = [1, 2, 3, 4, 5, 6, 7, 8, 9];
        let c = update_camera(&e, &mut X::default());
        assert_eq!(c.axes, [1, 4, 7, 2, 5, 8, 3, 6, 9]);
    }
    #[test]
    fn reorthogonalize_respects_tolerance_4() {
        let mut m = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        m[0] = 0x1003;
        let o = m;
        reorthogonalize(&mut m);
        assert_eq!(m, o);
        m[0] = 0x1010;
        reorthogonalize(&mut m);
        assert_eq!(m, [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000]);
    }
    #[test]
    fn variant_uses_other_offsets() {
        let mut e = state();
        e.car.variant = true;
        assert_eq!(
            update_camera(&e, &mut X::default()).pos,
            [101, 202, 303]
        );
    }
    #[test]
    fn state3_uses_pull() {
        let mut e = state();
        e.car_state = 3;
        let mut x = X::default();
        let c = update_camera(&e, &mut x);
        assert_eq!((x.atr, c.pos, c.pull_index), (1, [7, 8, 9], Some(4)));
        assert_eq!(c.published, [7, 8, 9]);
    }
    #[test]
    fn state0_is_wait_with_distance() {
        let mut e = state();
        e.car_state = 0;
        let mut x = X::default();
        let c = update_camera(&e, &mut x);
        assert_eq!(x.esp, vec![819.2]);
        assert_eq!((c.pos, c.distance, x.atr), ([1, 2, 3], Some(819.2), 0));
    }
    #[test]
    fn closed_menu_does_not_enter_in_cockpit() {
        let mut e = state();
        e.flags = 0x40;
        e.open_menu = false;
        assert_eq!(
            update_camera(&e, &mut X::default()).pos,
            [110, 220, 330]
        );
        e.open_menu = true;
        e.flags = 0xc0;
        assert_eq!(
            update_camera(&e, &mut X::default()).pos,
            [110, 220, 330]
        );
    }
    #[test]
    fn pull_flag_wins_to_state1() {
        let mut e = state();
        e.pull = 2;
        assert_eq!(update_camera(&e, &mut X::default()).pos, [7, 8, 9]);
    }
}

// The 24 h clock (FUN_004669e0, 0x4669e0)

use lm24_data::race_24h as c24;

/// Sound outputs of the flicker (`SoundSetSoundPos` + `PlaySample`).
pub trait ClockSound {
    /// `SoundSetSoundPos(pos_camera, 0)`.
    fn pos_camera(&mut self);
    /// `PlaySample(0, id, 16000, 0)`.
    fn sample(&mut self, id: u8);
}

/// The state of the clock between frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    pub spawn: i32,
    pub per_: i32,
    pub base: i32,
    pub scale: i32,
    pub last_a: u32,
    pub last_b: u32,
    pub flicker: bool,
    pub flicker_frames: i32,
    pub force: bool,
    pub force_colors: bool,
    /// `0x6fe17c`: the `0x6fd860` of the last colour recomputation. The object loop of `RaceRender`
    /// relights every object whose `+0x44` stamp is older.
    pub last_frame: i32,
    /// They persist between recomputations (0x4a92b0, 0x6fd79c).
    pub factor: f32,
    pub dark: u8,
    /// Everything the recomputation writes persists until the next one.
    pub dist_fog: f32,
    pub byte_fog: i32,
    pub sky: [u16; 3],
    pub fog: [u8; 3],
    pub by_hour: [u8; 3],
    pub clear: [u8; 3],
    pub sun: [i16; 3],
    /// 0x6fd916/918/91a: only written with a car (else the previous one stays).
    pub depth: [i16; 3],
    /// `DAT_006fd8ec` (the ambient of the cells) when `FUN_00467420` wrote it (scale > 0); `None` =
    /// that of the `.coN`.
    pub environment: Option<i32>,
}

impl Clock {
    /// `RaceBegin` sets both indices to `0x7fffffff` to force the 1st computation.
    pub fn new(spawn: i32, per_: i32, base: i32, scale: i32) -> Self {
        Clock {
            spawn,
            per_,
            base,
            scale,
            last_a: 0x7fff_ffff,
            last_b: 0x7fff_ffff,
            flicker: false,
            flicker_frames: 0,
            force: false,
            force_colors: false,
            last_frame: 0,
            factor: 0.0,
            dark: 0,
            dist_fog: 0.0,
            byte_fog: 0,
            sky: [0; 3],
            fog: [0; 3],
            by_hour: [0; 3],
            clear: [0; 3],
            sun: [0; 3],
            depth: [0; 3],
            environment: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClockInput {
    /// 0x6ea98c (5 = 24 h, 11 = frozen).
    pub kind: i32,
    /// 0x4bcf64 for type 5; else 0x4bc828.
    pub counter: i32,
    /// 0x6eae00 (1 rain, 3 storm).
    pub weather: u8,
    /// Rain (for the flicker).
    pub rain: bool,
    /// 0x4bc634 != 0.
    pub has_car: bool,
    /// 0x6fd856 == 1.
    pub fog_on: bool,
    /// 0x6fd954 != 0.
    pub visible_fog: bool,
    /// Slot 5 of the `.coN` (dword 0x70fbb4); index A is `floor(slot5*4096/360) & 0xfff`.
    pub slot5: i32,
    /// `0x6fd860` (the drawing frames): with the colour recomputation it goes to `0x6fe17c`
    /// (`0x466d05`/`0x466d5d`), [`Clock::last_frame`].
    pub frame: i32,
    /// Bases of the sun (slots 7/8/9: 0x70fbbc/c0/c4) -> 0x6fd8f8/8fe/904 (16 bits, <<6).
    pub base_sky: [i32; 3],
    /// Bases of the fog (slots 49-51: 0x70fc64/68/6c) -> bytes 0x6fd940/41/42.
    pub base_fog: [i32; 3],
    /// Bases of the sky quad (slots 28-30: 0x70fc10/14/18) -> bytes 0x6fd95c/5d/5e.
    pub base_quad: [i32; 3],
    /// Bases do clear (slots 31-33: 0x70fc1c/20/24) -> bytes 0x6fd95f/60/61.
    pub base_clear: [i32; 3],
    /// Sub-object of the car (+0x554): i16 3x3 matrix by rows (+0xc+6i); only columns 1 and 2
    /// count.
    pub car_matrix: [[i16; 3]; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClockOutput {
    pub hour: i32,
    pub factor: f32,
    pub dark: u8,
    pub night: u8,
    pub dist_fog: f32,
    pub byte_fog: i32,
    /// 0x7062d8.
    pub fog_ok: bool,
    /// 0x6fe21c.
    pub is_night: bool,
    pub index_a: u32,
    pub index_b: u32,
    /// There was a recomputation.
    pub recomputed: bool,
    /// Sun: v << 6 per channel (0x6fd8f8/8fe/904); weather 3: `(v<<6) >> 1`.
    pub sky: [u16; 3],
    /// Fog (bytes 0x6fd940/41/42).
    pub fog: [u8; 3],
    /// Sky quad (bytes 0x6fd95c/5d/5e).
    pub by_hour: [i32; 3],
    /// Clear (bytes 0x6fd95f/60/61).
    pub clear: [u8; 3],
    /// Direction of the light (0x6fd90a/90c/90e).
    pub sun: [i16; 3],
    /// 0x6fd916/918/91a.
    pub depth: [i16; 3],
    /// Scale > 0 -> call FUN_00467420.
    pub tick_weather: bool,
}

/// The `FUN_00494cd0` (floor to integer) of a value already in `double`.
fn floor(x: f64) -> i32 {
    x.floor() as i32
}

/// `1 − (d − a)/b`, stored in `float` (`FILD`, `FDIV float`, `FSUBR 1.0`, `FST float`).
fn curve_u(d: i32, a: i32, b: f32) -> f32 {
    (1.0 - f64::from(d - a) / f64::from(b)) as f32
}

/// `u·k·u + c` stored in `float` and then the floor (`FMUL k`, `FMUL u`, `FADD c`, `FSTP float`).
fn curve(u: f32, k: f32, c: f32) -> i32 {
    let u = f64::from(u);
    floor(f64::from((u * f64::from(k) * u + f64::from(c)) as f32))
}

impl Clock {
    /// `FUN_00467420` (`0x467420`), only with the time scale > 0 (`0x7062e4`): the ambient of the
    /// cells `0x6fd8ec` by the time of day.
    pub fn scale_light(&mut self, weather: u8) {
        let d = i32::from(self.dark);
        // `t` stays in `double` in `ST0` (`FST float` stores it, but `FMUL ST0` uses the register).
        let t = f64::from(0xff - d) / 255.0;
        self.environment = Some(floor(t * t * 200.0).max(100));
        if weather != 0 {
            return;
        }
        let sky = |v: i32| (v << 6) as u16;
        if d > 0x20 {
            let u = curve_u(d, 0x20, 223.0);
            // `0x4674a3`: `PUSH 0x406fe000` = `255.0` (the computed parabola is thrown away).
            self.sky = [sky(255), sky(curve(u, -191.0, 255.0)), sky(curve(u, -239.0, 255.0))];
            self.fog = [
                curve(u, -28.0, 128.0) as u8,
                curve(u, -64.0, 128.0) as u8,
                curve(u, -64.0, 128.0) as u8,
            ];
        } else {
            let u = curve_u(d, 4, 28.0);
            self.sky = [
                sky(curve(u, -127.0, 255.0)),
                sky(curve(u, 64.0, 64.0)),
                sky(curve(u, 112.0, 16.0)),
            ];
            // `0x467791`/`0x4677c3`: `PUSH 0x40500000` = `64.0` in the last two.
            self.fog = [curve(u, -36.0, 100.0) as u8, 64, 64];
        }
        // O *clear*: `k = floor(0x4a92b0 · {255, 64, 32})`.
        let factor = f64::from(self.factor);
        let ks = [255.0, 64.0, 32.0].map(|m: f64| floor(factor * m));
        self.clear = if d > 0x20 {
            let u = f64::from(curve_u(d, 0x20, 223.0));
            ks.map(|k| floor(f64::from((f64::from(k - 0xff) * u * u + 255.0) as f32)) as u8)
        } else {
            let u = f64::from(curve_u(d, 4, 28.0));
            ks.map(|k| floor(f64::from((f64::from(k) + f64::from(4 - k) * u * u) as f32)) as u8)
        };
    }
}

fn trunc_i(x: f32) -> i32 {
    x as i32
}

/// Index A: `(x ^ s) * 0xb60b60b7 >> 40`, `^ s`, `& 0xfff`, with `x = slot5 << 12` (=
/// `floor(slot5*4096/360)`).
fn index_of(slot5: i32) -> u32 {
    let x = (slot5 as u32) << 12;
    let s = ((x as i32) >> 31) as u32;
    let q = (((x ^ s) as u64 * 0xb60b_60b7u64) >> 40) as u32;
    (q ^ s) & 0xfff
}

/// Sine table 0x4b619a (Data\cos.bin), indexed `& 0xfff`.
fn tab(i: u32) -> i32 {
    lm24_data::cos::sin_exact_q12((i & 0xfff) as usize) as i32
}

impl Clock {
    /// Once per frame.
    pub fn run_step(
        &mut self,
        e: &ClockInput,
        rng: &mut dyn Random,
        sound: &mut dyn ClockSound,
    ) -> ClockOutput {
        // 1
        let span = self.per_ - self.spawn;
        let night = c24::DAY_SECONDS - span;
        let midday = c24::midday(self.spawn, self.per_);
        let dusk_mark = midday + c24::HALF_DAY;
        let day_window = c24::day_window(self.spawn, self.per_);
        // 2
        let counter = if e.kind == c24::SESSION_CLOCK_FROZEN {
            0
        } else {
            e.counter
        };
        let hour = c24::hour_of_day(self.base, self.scale, counter);
        // 3
        let d = c24::circular_distance(hour, midday);
        let fog_ok = !e.fog_on && d <= day_window;
        // 4
        let d2 = c24::circular_distance(hour, dusk_mark);
        let is_night = d2 <= night / 2;
        // 5
        let a = index_of(e.slot5);
        // time + 86400 before subtracting, mod 86400 with a positive remainder (0x466ab1..)
        let b = if is_night {
            let t = (hour + c24::DAY_SECONDS - self.per_).rem_euclid(c24::DAY_SECONDS);
            let v = (t * 180) as f32 / night as f32 + 180.0;
            trunc_i(v * 4096.0 / 360.0) & 0xfff
        } else {
            let t = (hour + c24::DAY_SECONDS - self.spawn).rem_euclid(c24::DAY_SECONDS);
            let v = (t * 180) as f32 / span as f32;
            trunc_i(v * 4096.0 / 360.0) & 0xfff
        } as u32;
        // 6
        if e.rain && !self.flicker && rng.below(255) == 0 {
            self.flicker = true;
            self.flicker_frames = rng.below(10) as i32 + 5;
        }
        if self.flicker {
            self.force = true;
            self.force_colors = true;
        }
        // 7
        if a != self.last_a || b != self.last_b {
            self.force_colors = true;
            self.force = true;
        }
        // 8
        let mut recomputed = false;
        if self.force {
            recomputed = true;
            if self.force_colors {
                self.force_colors = false;
                self.last_frame = e.frame;
                self.last_a = a;
                self.last_b = b;
            }
            let mut factor = if d < day_window {
                (day_window - d) as f32 / day_window as f32
            } else {
                0.0
            };
            let mut dark = trunc_i(factor * 255.0);
            if e.weather == 1 {
                dark >>= 1;
                factor = dark as f32 / 255.0;
            }
            if e.weather == 3 {
                dark >>= 2;
                factor = dark as f32 / 255.0;
            }
            if dark < 4 {
                dark = 4;
                factor = 4.0 / 255.0;
            }
            // 0x466d4c/0x466d77: the force flag is cleared in the middle of the body; the end of
            // the flicker (0x466e96) sets it again.
            self.force = false;
            if e.rain && self.flicker {
                let r = rng.below(256) as i32;
                if dark < r {
                    factor = r as f32 / 255.0;
                    dark = r;
                }
                self.flicker_frames -= 1;
                if self.flicker_frames == 0 {
                    self.flicker = false;
                    self.force = true;
                    self.force_colors = true;
                    sound.pos_camera();
                    sound.sample(rng.below(2) as u8 + 0x2a);
                }
            }
            self.factor = factor;
            self.dark = dark as u8;
            // three triples of bytes (without <<6) and that of the sun (16 bits, <<6)
            const SUB: [i32; 3] = [5, 5, 10];
            for i in 0..3 {
                let c = e.base_sky[i];
                let v = trunc_i((c >> 2) as f32 + (c - (c >> 2)) as f32 * factor);
                let mut w = (v << 6) as i16;
                if e.weather == 3 {
                    w >>= 1;
                }
                self.sky[i] = w as u16;
                let n = e.base_fog[i];
                self.fog[i] = trunc_i((n >> 2) as f32 + (n - (n >> 2)) as f32 * factor) as u8;
                let q = e.base_quad[i];
                self.by_hour[i] = trunc_i((q - SUB[i]) as f32 * factor + SUB[i] as f32) as u8;
                let c = e.base_clear[i];
                self.clear[i] = if self.scale > 0 {
                    trunc_i((c - SUB[i]) as f32 * factor + SUB[i] as f32) as u8
                } else {
                    c as u8
                };
            }
            // direction of the light
            let (ca, sa) = (tab(a + 0x400) * 3000 >> 12, tab(a) * 3000 >> 12);
            let (cb, sb) = (tab(b + 0x400), tab(b));
            self.sun = [
                ((ca * cb) >> 12) as i16,
                ((sb * 3000) >> 12) as i16,
                ((sa * cb) >> 12) as i16,
            ]
            .map(|x| x.wrapping_neg());
            // 11
            let mut fd08 = 1.0 - factor * 4.0;
            if fd08 < 0.0 {
                fd08 = 0.0;
            }
            self.dist_fog = fd08;
            self.byte_fog = if e.visible_fog {
                trunc_i(fd08 * 255.0).max(0xc4)
            } else {
                0
            };
            // the lens reflection (ambient) is written and cleared in the original; only the depth
            // remains
            if e.has_car {
                for (i, m) in e.car_matrix.iter().enumerate() {
                    self.depth[i] =
                        ((m[1] as i32 * -1000 + m[2] as i32 * 3000) >> 12) as i16;
                }
            }
            // `0x467413`, still inside the recomputation (`0x466cf6` skips it without `0x70fd04`).
            if self.scale > 0 {
                self.scale_light(e.weather);
            }
        }
        ClockOutput {
            hour,
            factor: self.factor,
            dark: self.dark,
            night: 255 - self.dark,
            dist_fog: self.dist_fog,
            byte_fog: self.byte_fog,
            fog_ok,
            is_night,
            index_a: a,
            index_b: b,
            recomputed,
            sky: self.sky,
            fog: self.fog,
            by_hour: self.by_hour.map(i32::from),
            clear: self.clear,
            sun: self.sun,
            depth: self.depth,
            tick_weather: self.scale > 0,
        }
    }
}

// The drawing of a frame (`RaceRender`, 0x4584a0): the order of the 13 steps and their guards.

/// The product of 3x3 matrices of `i16` Q12 (`FUN_00452e00`/`FUN_0042a870`: `A·B >> 12`).
pub fn mat_mul_q12(a: &[i16; 9], b: &[i16; 9]) -> [i16; 9] {
    let mut c = [0i16; 9];
    for i in 0..3 {
        for j in 0..3 {
            let s: i32 = (0..3)
                .map(|k| a[i * 3 + k] as i32 * b[k * 3 + j] as i32)
                .sum();
            c[i * 3 + j] = (s >> 12) as i16;
        }
    }
    c
}

/// Blocks published in step 1 (unconditional, `0x458783`+).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Matrices {
    /// 0x6c9b70/74/78: smoothed light level (0..255), fog distance, Q12 time.
    pub light: [i32; 3],
    /// 0x6fe1f4 <- 0x6fd91c (9 `i16`): BSS without a writer in the .exe -> always zeros.
    pub aux: [i16; 9],
    /// 0x6fe206 <- 0x6fd92e (rotation of the two angles of the .coN).
    pub rot: [i16; 9],
    /// 0x7067e2 <- 0x6fd90a (base of the sun).
    pub base_sun: [i16; 9],
    /// 0x7067f4 = rot · camera(0x6fd428).
    pub prod_rot: [i16; 9],
    /// 0x706806 = aux · camera(0x6fd428).
    pub prod_aux: [i16; 9],
}

/// Light matrix 0x6fe184 (18 B = 9 `i16`): only the first coefficients (indices 0,3,6) are
/// non-zero.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Colors {
    pub m: [i16; 9],
}

/// Bases 0x70842c (20 B): without the camera position.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bases {
    /// 0x70842c: `[c2, c1, c0, level]`.
    pub color_a: [u8; 4],
    /// 0x708430: `[ff, ff, ff, level]`.
    pub color_b: [u8; 4],
    /// 0x708434: `(i16 0x6fd442, i16 0x6fd43c, 0)`, not normalised here (`FUN_0042a660`).
    pub vec: [i32; 3],
}

/// Mask 0x6fd424 (0x458630..0x4586ad): bit `i` if the camera (X, Z) falls in a box `{x0,x1,z0,z1}`
/// of region `i`.
pub fn region_mask(regions: &[Vec<[i32; 4]>], x: i32, z: i32) -> u32 {
    let mut m = 0u32;
    for (i, boxes) in regions.iter().take(32).enumerate() {
        if boxes
            .iter()
            .any(|c| x >= c[0] && x <= c[1] && z >= c[2] && z <= c[3])
        {
            m |= 1 << i;
        }
    }
    m
}

pub struct DrawingState<'a> {
    pub camera: &'a Camera,
    pub clock: &'a ClockOutput,
    /// 0x6fd414: the camera changed; RaceRender clears it at the end (0x45953a).
    pub camera_changed: bool,
    pub sky_on: bool,
    /// 0x6eadd8 == 1.
    pub transparencies: bool,
    pub fog: bool,
    /// 0x706268 != 0.
    pub environment_sound: bool,
    /// 0x6eae00 == 3.
    pub kind_3_sound: bool,
    /// 0x706255 (pause).
    pub pause: bool,
    /// 0x706254 (stopped).
    pub stopped: bool,
    pub kind: i32,
    /// 0x6fd860 before the drawing.
    pub frame: i64,
    /// 0x6fb784: the 32 regions, each one with its boxes.
    pub regions: &'a [Vec<[i32; 4]>],
    /// 0x6c9f54 != 0: the mask is zero.
    pub without_regions: bool,
    /// 0x6fd8e8/ec/f0; the first one already with the sun glare (`sun::Dazzle`).
    pub base_light: [i32; 3],
    /// 0x6fd428 (camera matrix).
    pub m_cam: [i16; 9],

    /// 0x6fd92e.
    pub m_rot: [i16; 9],
    /// 0x6fd90a.
    pub base_sun: [i16; 9],
    /// 0x6fd940 (3 bytes).
    pub color_940: [u8; 3],
    /// (i16 0x6fd442, i16 0x6fd43c).
    pub ang: [i16; 2],
    /// `[volume, Hz]` = tab[sample].+0x04 / +0x08 (BSS: comes from the running game).
    pub vol_sound_hz: [i32; 2],
}

pub trait Drawer {
    fn camera(&mut self, m: &Matrices);
    /// With the sky off it clears; with it on it draws the 5 bands.
    fn sky(&mut self, on: bool);
    /// `environment` = (mask & 0xc000) != 0 -> `SoundSetEnvironment`.
    fn regions(&mut self, mask: u32, environment: bool);
    fn publish(&mut self, colors: &Colors, bases: &Bases);
    fn track(&mut self, mask: u32);
    fn objects(&mut self, frame: i64);
    fn transparencies(&mut self);
    fn restored_alpha(&mut self);
    fn count(&mut self);
    fn effects(&mut self);
    /// `PlaySample(0, sample, volume, hz)`; sample 0x29 if 0x6eae00 == 3, else 0x23.
    fn environment_sound(&mut self, sample: u8, volume: i32, hz: i32);
    fn close(&mut self);
    fn keep_camera(&mut self);
    /// `(*0x6fd7bc)` (type 5) or `(*0x6fd7a8)`.
    fn kind_final(&mut self, tipo5: bool);
}

/// Returns the new 0x6fd860: goes up by 1 only if `!pause && !stopped`, at the end.
pub fn draw(e: &mut DrawingState, d: &mut dyn Drawer) -> i64 {
    let m = Matrices {
        light: e.base_light,
        aux: [0; 9],
        rot: e.m_rot,
        base_sun: e.base_sun,
        prod_rot: mat_mul_q12(&e.m_rot, &e.m_cam),
        prod_aux: mat_mul_q12(&[0; 9], &e.m_cam),
    };
    d.camera(&m);
    d.sky(e.sky_on);
    let mask = if e.without_regions {
        0
    } else {
        region_mask(e.regions, e.camera.pos[0], e.camera.pos[2])
    };
    d.regions(mask, mask & 0xc000 != 0);
    let c = e.clock.sky;
    let colors = Colors {
        m: [c[0] as i16, 0, 0, c[1] as i16, 0, 0, c[2] as i16, 0, 0],
    };
    let level = (e.base_light[0] & 0xff) as u8;
    let k = e.color_940;
    let bases = Bases {
        color_a: [k[2], k[1], k[0], level],
        color_b: [0xff, 0xff, 0xff, level],
        vec: [e.ang[0] as i32, e.ang[1] as i32, 0],
    };
    d.publish(&colors, &bases);
    d.track(mask);
    d.objects(e.frame);
    if e.transparencies {
        d.transparencies();
        d.restored_alpha();
    }
    d.count();
    if !e.fog && !e.pause {
        d.effects();
    }
    if e.environment_sound {
        let a = if e.kind_3_sound { 0x29 } else { 0x23 };
        d.environment_sound(a, e.vol_sound_hz[0], e.vol_sound_hz[1]);
    }
    d.close();
    d.keep_camera();
    d.kind_final(e.kind == 5);
    e.camera_changed = false;
    if !e.pause && !e.stopped {
        e.frame + 1
    } else {
        e.frame
    }
}

#[cfg(test)]
mod tests_fr08 {
    use super::*;

    #[derive(Default)]
    struct D(Vec<String>);
    impl D {
        fn p(&mut self, s: &str) {
            self.0.push(s.to_string());
        }
    }
    impl Drawer for D {
        fn camera(&mut self, m: &Matrices) {
            self.p(&format!("camera:{:?}", m));
        }
        fn sky(&mut self, l: bool) {
            self.p(if l { "sky" } else { "sky:clear" });
        }
        fn regions(&mut self, m: u32, a: bool) {
            self.p(&format!("regions:{m}:{a}"));
        }
        fn publish(&mut self, c: &Colors, b: &Bases) {
            self.p(&format!("publish:{:?}:{:?}", c, b));
        }
        fn track(&mut self, m: u32) {
            self.p(&format!("track:{m}"));
        }
        fn objects(&mut self, _: i64) {
            self.p("objects");
        }
        fn transparencies(&mut self) {
            self.p("transparencies");
        }
        fn restored_alpha(&mut self) {
            self.p("alfa_reposto");
        }
        fn count(&mut self) {
            self.p("count");
        }
        fn effects(&mut self) {
            self.p("effects");
        }
        fn environment_sound(&mut self, s: u8, v: i32, h: i32) {
            self.p(&format!("sound:{}:{}:{}", s, v, h));
        }
        fn close(&mut self) {
            self.p("close");
        }
        fn keep_camera(&mut self) {
            self.p("store_camera");
        }
        fn kind_final(&mut self, t5: bool) {
            self.p(if t5 { "7bc" } else { "7a8" });
        }
    }

    fn clock() -> ClockOutput {
        ClockOutput {
            factor: 1.0,
            ..Default::default()
        }
    }

    fn run(f: impl FnOnce(&mut DrawingState), d: &mut D) -> i64 {
        let c = Camera::default();
        let r = clock();
        let reg: Vec<Vec<[i32; 4]>> = vec![];
        let mut e = DrawingState {
            camera: &c,
            clock: &r,
            camera_changed: false,
            sky_on: true,
            transparencies: true,
            fog: false,
            environment_sound: true,
            kind_3_sound: false,
            pause: false,
            stopped: false,
            kind: 0,
            frame: 10,
            regions: &reg,
            without_regions: false,
            base_light: [0; 3],
            m_cam: [0; 9],
            vol_sound_hz: [0, 0],
            m_rot: [0; 9],
            base_sun: [0; 9],
            color_940: [0; 3],
            ang: [0; 2],
        };
        f(&mut e);
        draw(&mut e, d)
    }

    fn order(d: &D) -> Vec<&str> {
        d.0.iter()
            .map(|s| s.as_str())
            .filter(|s| !matches!(*s, "alfa_reposto" | "store_camera" | "7a8" | "7bc"))
            .map(|s| s.split(':').next().unwrap())
            .collect()
    }

    fn find<'a>(d: &'a D, p: &str) -> &'a str {
        d.0.iter().find(|s| s.starts_with(p)).unwrap()
    }

    #[test]
    fn step_t1_order() {
        let mut d = D::default();
        run(|_| {}, &mut d);
        assert_eq!(
            order(&d),
            [
                "camera",
                "sky",
                "regions",
                "publish",
                "track",
                "objects",
                "transparencies",
                "count",
                "effects",
                "sound",
                "close"
            ]
        );
    }

    #[test]
    fn counter_0x706255_t2_guards_is_0x706254() {
        let mut d = D::default();
        assert_eq!(run(|_| {}, &mut d), 11);
        assert_eq!(run(|e| e.pause = true, &mut d), 10);
        assert_eq!(run(|e| e.stopped = true, &mut d), 10);
        assert_eq!(run(|_| {}, &mut d), 11);
    }

    #[test]
    fn t3_sky() {
        let mut d = D::default();
        run(|e| e.sky_on = false, &mut d);
        assert!(d.0.contains(&"sky:clear".to_string()) && !d.0.contains(&"sky".to_string()));
        let mut d = D::default();
        run(|_| {}, &mut d);
        assert!(d.0.contains(&"sky".to_string()));
    }

    #[test]
    fn t4_transparencies() {
        let mut d = D::default();
        run(|e| e.transparencies = false, &mut d);
        assert!(!d
            .0
            .iter()
            .any(|s| s == "transparencies" || s == "alfa_reposto"));
        let mut d = D::default();
        run(|_| {}, &mut d);
        let i = d.0.iter().position(|s| s == "transparencies").unwrap();
        assert_eq!(d.0[i + 1], "alfa_reposto");
    }

    #[test]
    fn t5_effects() {
        for (nev, pause, expected) in [
            (true, false, false),
            (false, false, true),
            (false, true, false),
        ] {
            let mut d = D::default();
            run(
                |e| {
                    e.fog = nev;
                    e.pause = pause;
                },
                &mut d,
            );
            assert_eq!(
                d.0.iter().any(|s| s == "effects"),
                expected,
                "{nev} {pause}"
            );
        }
    }

    #[test]
    fn t6_sound_environment_is_sample_0x29_or_0x23() {
        let mut d = D::default();
        run(|e| e.environment_sound = false, &mut d);
        assert!(!d.0.iter().any(|s| s.starts_with("sound")));
        let mut d = D::default();
        run(|e| e.kind_3_sound = true, &mut d);
        assert!(d.0.contains(&"sound:41:0:0".to_string()));
        let mut d = D::default();
        run(|_| {}, &mut d);
        assert!(d.0.contains(&"sound:35:0:0".to_string()));
        let mut d = D::default();
        run(|e| e.vol_sound_hz = [16000, 22050], &mut d);
        assert_eq!(d.0.iter().filter(|s| s.starts_with("sound")).count(), 1);
        assert!(d.0.contains(&"sound:35:16000:22050".to_string()));
    }

    #[test]
    fn t17_camera_changed_and_clears_in_end_and_inclusive_boxes() {
        let mut d = D::default();
        let c = Camera::default();
        let r = clock();
        let reg: Vec<Vec<[i32; 4]>> = vec![];
        let mut e = DrawingState {
            camera: &c,
            clock: &r,
            camera_changed: true,
            sky_on: true,
            transparencies: false,
            fog: false,
            environment_sound: false,
            kind_3_sound: false,
            pause: false,
            stopped: false,
            kind: 0,
            frame: 0,
            regions: &reg,
            without_regions: false,
            base_light: [0; 3],
            m_cam: [0; 9],
            m_rot: [0; 9],
            base_sun: [0; 9],
            color_940: [0; 3],
            ang: [0; 2],
            vol_sound_hz: [0, 0],
        };
        draw(&mut e, &mut d);
        assert!(!e.camera_changed);
        let reg = vec![vec![[0, 10, 20, 30]]];
        assert_eq!(region_mask(&reg, 0, 20), 1);
        assert_eq!(region_mask(&reg, 10, 30), 1);
        assert_eq!(region_mask(&reg, 11, 30), 0);
        assert_eq!(region_mask(&reg, 10, 19), 0);
    }

    #[test]
    fn t7_closing_guard_before_kind() {
        let mut d = D::default();
        run(|e| e.kind = 5, &mut d);
        let n = d.0.len();
        assert_eq!(&d.0[n - 3..], ["close", "store_camera", "7bc"]);
        let mut d = D::default();
        run(|e| e.kind = 2, &mut d);
        assert_eq!(d.0.last().unwrap(), "7a8");
    }

    #[test]
    fn t14_mask_is_computed_inside() {
        let reg = vec![
            vec![[0, 10, 0, 10]],
            vec![[100, 200, 0, 10], [0, 5, 0, 5]],
            vec![],
        ];
        assert_eq!(region_mask(&reg, 3, 3), 0b011);
        assert_eq!(region_mask(&reg, 150, 5), 0b010);
        assert_eq!(region_mask(&reg, 50, 50), 0);
        let mut reg = vec![vec![]; 32];
        reg[14] = vec![[0, 10, 0, 10]];
        let c = Camera::default();
        let r = clock();
        let mut d = D::default();
        let mut e = DrawingState {
            camera: &c,
            clock: &r,
            camera_changed: false,
            sky_on: true,
            transparencies: false,
            fog: false,
            environment_sound: false,
            kind_3_sound: false,
            pause: false,
            stopped: false,
            kind: 0,
            frame: 0,
            regions: &reg,
            without_regions: false,
            base_light: [0; 3],
            m_cam: [0; 9],
            vol_sound_hz: [0, 0],
            m_rot: [0; 9],
            base_sun: [0; 9],
            color_940: [0; 3],
            ang: [0; 2],
        };
        draw(&mut e, &mut d);
        assert_eq!(find(&d, "regions"), "regions:16384:true");
        assert_eq!(find(&d, "track"), "track:16384");
        e.without_regions = true;
        let mut d = D::default();
        draw(&mut e, &mut d);
        assert_eq!(find(&d, "regions"), "regions:0:false");
    }

    #[test]
    fn t15_matrices_and_bases() {
        const I: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        let m = [1, 2, 3, 4, 5, 6, 7, 8, 9];
        assert_eq!(mat_mul_q12(&m, &I), m);
        assert_eq!(mat_mul_q12(&I, &m), m);
        let a = [4096, 4096, 0, 0, 0, 0, 0, 0, 0];
        let b = [0, 0, 0, 5, 6, 7, 0, 0, 0];
        assert_eq!(mat_mul_q12(&a, &b), [5, 6, 7, 0, 0, 0, 0, 0, 0]);
        assert_eq!(mat_mul_q12(&b, &a), [0, 0, 0, 5, 5, 0, 0, 0, 0]);
        let mut d = D::default();
        run(
            |e| {
                e.m_cam = I;
                e.m_rot = m;

                e.base_light = [300, 120, 2048];
                e.color_940 = [1, 2, 3];
                e.ang = [-5, 7];
            },
            &mut d,
        );
        let c = find(&d, "camera");
        assert!(c.contains("prod_rot: [1, 2, 3, 4, 5, 6, 7, 8, 9]"), "{c}");
        assert!(c.contains("aux: [0, 0, 0, 0, 0, 0, 0, 0, 0]"), "{c}");
        assert!(c.contains("prod_aux: [0, 0, 0, 0, 0, 0, 0, 0, 0]"), "{c}");
        let p = find(&d, "publish");
        assert!(p.contains("color_a: [3, 2, 1, 44]"), "{p}");
        assert!(p.contains("color_b: [255, 255, 255, 44]"), "{p}");
        assert!(p.contains("vec: [-5, 7, 0]"), "{p}");
    }

    #[test]
    fn t16_colors_only_with_coefficient_1() {
        let c = Camera::default();
        let r = ClockOutput {
            sky: [64, 128, 192],
            ..Default::default()
        };
        let reg: Vec<Vec<[i32; 4]>> = vec![];
        let mut e = DrawingState {
            camera: &c,
            clock: &r,
            camera_changed: false,
            sky_on: true,
            transparencies: false,
            fog: false,
            environment_sound: false,
            kind_3_sound: false,
            pause: false,
            stopped: false,
            kind: 0,
            frame: 0,
            regions: &reg,
            without_regions: false,
            base_light: [0; 3],
            m_cam: [0; 9],
            vol_sound_hz: [0, 0],
            m_rot: [0; 9],
            base_sun: [0; 9],
            color_940: [0; 3],
            ang: [0; 2],
        };
        let mut d = D::default();
        draw(&mut e, &mut d);
        assert!(find(&d, "publish").contains("m: [64, 0, 0, 128, 0, 0, 192, 0, 0]"));
    }
}

#[cfg(test)]
mod tests_fr01 {
    use super::*;

    struct Rng(Vec<(u32, u32)>);
    impl Random for Rng {
        fn below(&mut self, n: u32) -> u32 {
            let (m, v) = self.0.remove(0);
            assert_eq!(m, n, "module of the call");
            v
        }
    }
    #[derive(Default)]
    struct S(Vec<String>);
    impl ClockSound for S {
        fn pos_camera(&mut self) {
            self.0.push("pos".into());
        }
        fn sample(&mut self, id: u8) {
            self.0.push(format!("a{id:x}"));
        }
    }

    fn rel(base: i32, scale: i32) -> Clock {
        Clock::new(21_600, 79_200, base, scale)
    }
    fn run_step(r: &mut Clock, e: &ClockInput) -> ClockOutput {
        r.run_step(e, &mut Rng(vec![]), &mut S::default())
    }
    fn ent() -> ClockInput {
        ClockInput {
            kind: 5,
            ..Default::default()
        }
    }

    #[test]
    fn table_hour_dark_factor_night() {
        for (h, esc, noi) in [
            (50_400, 255u8, 0u8),
            (43_200, 198, 57),
            (28_800, 85, 170),
            (21_600, 28, 227),
            (82_800, 4, 251),
            (0, 4, 251),
            (18_000, 4, 251),
        ] {
            let s = run_step(&mut rel(h, 120), &ent());
            assert_eq!((s.hour, s.dark, s.night), (h, esc, noi), "hour {h}");
        }
        assert_eq!(run_step(&mut rel(50_400, 120), &ent()).factor, 1.0);
    }

    #[test]
    fn time_step_is_frozen() {
        let mut e = ent();
        e.counter = 1;
        assert_eq!(run_step(&mut rel(50_400, 120), &e).hour, 50_404);
        assert_eq!(run_step(&mut rel(50_400, 1), &e).hour, 50_400);
        e.kind = 11;
        e.counter = 999_999;
        assert_eq!(run_step(&mut rel(50_400, 120), &e).hour, 50_400);
        e.kind = 5;
        e.counter = 1;
        assert_eq!(run_step(&mut rel(86_399, 120), &e).hour, 3);
    }

    #[test]
    fn minimum_4_half_night() {
        let s = run_step(&mut rel(0, 120), &ent());
        assert_eq!(s.dark, 4);
        assert_eq!(s.factor, 4.0 / 255.0);
        assert_ne!(s.factor, 0.0);
    }

    #[test]
    fn weather_class_after_minimum() {
        let mut e = ent();
        e.weather = 1;
        assert_eq!(run_step(&mut rel(50_400, 0), &e).dark, 127);
        e.weather = 3;
        let s = run_step(&mut rel(50_400, 0), &e);
        assert_eq!(s.dark, 63);
        assert_eq!(s.factor, 63.0 / 255.0);
        assert_eq!(run_step(&mut rel(21_600, 0), &e).dark, 7);
        e.weather = 1;
        assert_eq!(run_step(&mut rel(21_600, 0), &e).dark, 14);
        assert_eq!(run_step(&mut rel(0, 0), &e).dark, 4);
    }

    #[test]
    fn distance_fog_and_byte() {
        let mut e = ent();
        let s = run_step(&mut rel(50_400, 0), &e);
        assert_eq!((s.dist_fog, s.byte_fog), (0.0, 0));
        e.visible_fog = true;
        let s = run_step(&mut rel(50_400, 0), &e);
        assert_eq!(s.byte_fog, 0xc4);
        e.visible_fog = false;
        let s = run_step(&mut rel(0, 0), &e);
        assert!((s.dist_fog - 0.937254).abs() < 1e-5);
        assert_eq!(s.byte_fog, 0);
        e.visible_fog = true;
        assert_eq!(run_step(&mut rel(0, 0), &e).byte_fog, 239); // trunc(0.937254*255)
    }

    #[test]
    fn flicker_from_rain() {
        let mut r = rel(0, 0);
        let mut e = ent();
        e.rain = true;
        let mut sound = S::default();
        let mut rng = Rng(vec![(255, 0), (10, 3), (256, 100)]);
        let s = r.run_step(&e, &mut rng, &mut sound);
        assert!(r.flicker && r.force_colors_or_recomputed(&s));
        assert_eq!(r.flicker_frames, 7);
        assert_eq!(s.dark, 100);
        assert_eq!(s.factor, 100.0 / 255.0);
        assert!(sound.0.is_empty());
        r.flicker_frames = 1;
        let mut rng = Rng(vec![(256, 0), (2, 1)]);
        let s = r.run_step(&e, &mut rng, &mut sound);
        assert!(!r.flicker && r.force && r.force_colors);
        assert_eq!(s.dark, 4);
        assert_eq!(sound.0, vec!["pos".to_string(), "a2b".to_string()]);
    }

    impl Clock {
        fn force_colors_or_recomputed(&self, s: &ClockOutput) -> bool {
            s.recomputed
        }
    }

    #[test]
    fn sun_indices_only_recomputes_if_change() {
        let mut r = rel(50_400, 0);
        let e = ent();
        let s1 = run_step(&mut r, &e);
        assert!(s1.recomputed);
        assert_eq!(r.last_b, s1.index_b);
        assert!(!r.force);
        let s2 = run_step(&mut r, &e);
        assert!(!s2.recomputed);
        assert_eq!(s2.dark, s1.dark);
        r.base = 50_400 + 100;
        assert!(run_step(&mut r, &e).recomputed);
        let mut e2 = e;
        e2.slot5 = 5;
        assert!(run_step(&mut r, &e2).recomputed);
        assert!(!run_step(&mut r, &e2).recomputed);
    }

    #[test]
    fn index_b_day_is_night() {
        // 14:00: (28800*180/57600)=90 -> 90*4096/360 = 1024
        assert_eq!(run_step(&mut rel(50_400, 0), &ent()).index_b, 1024);
        // 08:00: 7200*180/57600 = 22,5 -> 256
        assert_eq!(run_step(&mut rel(28_800, 0), &ent()).index_b, 256);
        assert_eq!(run_step(&mut rel(21_600, 0), &ent()).index_b, 0);
        let s = run_step(&mut rel(79_200, 0), &ent());
        assert!(s.is_night);
        assert_eq!(s.index_b, 2048);
    }

    #[test]
    fn scale_467420_light() {
        let mut r = Clock::new(0, 0, 0, 120);
        r.dark = 255;
        r.factor = 1.0;
        r.scale_light(0);
        assert_eq!(r.environment, Some(100));
        assert_eq!(r.sky, [255 << 6; 3]);
        assert_eq!(r.fog, [128; 3]);
        assert_eq!(r.clear, [255; 3]);

        r.dark = 4;
        r.factor = 4.0 / 255.0;
        r.scale_light(0);
        // (251/255)² · 200 = 193,77.
        assert_eq!(r.environment, Some(193));
        assert_eq!(r.sky, [128 << 6; 3]);
        assert_eq!(r.fog, [64, 64, 64]);
        assert_eq!(r.clear, [4; 3]);

        let before = (r.sky, r.fog, r.clear);
        r.dark = 128;
        r.scale_light(1);
        assert_eq!((r.sky, r.fog, r.clear), before);
        assert_eq!(r.environment, Some(100));
    }

    #[test]
    fn weather_tick_only_with_scale() {
        assert!(run_step(&mut rel(0, 120), &ent()).tick_weather);
        assert!(!run_step(&mut rel(0, 0), &ent()).tick_weather);
    }

    #[test]
    fn colors_bytes_without_shift_is_bases_5_5_10() {
        let mut e = ent();
        e.weather = 2;
        e.base_fog = [200, 100, 40];
        e.base_quad = [100; 3];
        e.base_clear = [150; 3];
        let s = run_step(&mut rel(0, 120), &e);
        assert_eq!(s.fog, [52, 26, 10]);
        assert_eq!(s.by_hour, [6, 6, 11]);
        assert_eq!(s.clear, [7, 7, 12]);
        let s = run_step(&mut rel(50_400, 120), &e);
        assert_eq!(s.fog, [200, 100, 40]);
        assert_eq!(s.by_hour, [100; 3]);
        assert_eq!(s.clear, [150; 3]);
    }

    #[test]
    fn clear_scale_not_positive_is_raw_copy() {
        let mut e = ent();
        e.base_clear = [150, 151, 0x1ff];
        assert_eq!(run_step(&mut rel(0, 0), &e).clear, [150, 151, 0xff]);
        assert_ne!(run_step(&mut rel(0, 120), &e).clear, [150, 151, 0xff]);
    }

    #[test]
    fn the_16_bit_sun_with_shift_6_is_weather_3_after_shift() {
        let mut e = ent();
        e.base_sky = [100; 3];
        let s = run_step(&mut rel(0, 0), &e);
        assert_eq!(s.sky, [26u16 << 6; 3]);
        e.weather = 3;
        let s = run_step(&mut rel(50_400, 0), &e);
        assert_eq!(s.sky, [1376u16; 3]);
    }

    #[test]
    fn index_and_division_per_360() {
        for v in 0..4096i32 {
            let mut e = ent();
            e.slot5 = v;
            let a = run_step(&mut rel(50_400, 0), &e).index_a;
            assert_eq!(a, ((v as u32 * 4096) / 360) & 0xfff, "slot5 {v}");
        }
        let mut e = ent();
        e.slot5 = 90;
        assert_eq!(run_step(&mut rel(50_400, 0), &e).index_a, 1024);
    }

    #[test]
    fn night_index_b_carries_more_86400() {
        // 00:00: t = (0+86400-79200) = 7200 -> (7200*180/28800 + 180)*4096/360 = 2560
        let s = run_step(&mut rel(0, 0), &ent());
        assert!(s.is_night);
        assert_eq!(s.index_b, 2560);
        assert_eq!(run_step(&mut rel(21_600, 0), &ent()).index_b, 0);
    }

    #[test]
    fn sun_direction_by_sine_table() {
        // 08:00: B = 256 (sB 1567, cB 3784); A = 0 (cA 4096, sA 0)
        let s = run_step(&mut rel(28_800, 0), &ent());
        assert_eq!(s.sun, [-2771, -1147, 0]);
        // A = 1024 (slot5 90): cA 0, sA 4096
        let mut e = ent();
        e.slot5 = 90;
        assert_eq!(run_step(&mut rel(28_800, 0), &e).sun, [0, -1147, -2771]);
    }

    #[test]
    fn depth_only_with_car_and_persists() {
        let mut e = ent();
        e.car_matrix = [[0, 10, 20], [0, 30, 40], [0, 50, 60]];
        let mut r = rel(50_400, 0);
        assert_eq!(run_step(&mut r, &e).depth, [0; 3]);
        e.has_car = true;
        r.base = 0;
        assert_eq!(run_step(&mut r, &e).depth, [12, 21, 31]);
        e.has_car = false;
        r.base = 50_400;
        assert_eq!(run_step(&mut r, &e).depth, [12, 21, 31]);
    }

    #[test]
    fn force_arms_recompute_without_change_indices_and_clears_in_body() {
        let mut r = rel(50_400, 0);
        let e = ent();
        assert!(run_step(&mut r, &e).recomputed);
        assert!(!run_step(&mut r, &e).recomputed);
        r.force = true;
        assert!(run_step(&mut r, &e).recomputed);
        assert!(!r.force);
    }
}
