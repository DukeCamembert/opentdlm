//! Audio: the engine decides what to play and the host sends it to the sound card.
//!
//! This module is the sound scene of the race: it joins the voices (the engine loops, the
//! commentary and the effects) into blocks of samples and hands them to an [`Output`]. Pure Rust:
//! it opens no device and creates no threads. `lm24-audio-cpal` implements [`Output`] on top of
//! `cpal`.
//!
//! ```text
//! lm24-data::audio_mix      the maths (resampling, gain, attenuation, pan)
//! lm24-data::audio_race     the original's rules (attenuation, gain, pitch, table)
//! lm24-engine::audio        (this one) the scene: what to play, at what pitch and where
//! ```

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use lm24_data::audio_race::{self, CommentIndex};
use lm24_data::audio_mix::{self, Listener, Vec3, Voice};
use lm24_data::engine_audio::{self, RegimeThresholds, SampleTable};
use lm24_data::cav;
use lm24_data::sam::SampleBank;

/// The largest possible delta adjustment (`1 − 10·f` with `f = −0.5` → `1.5`), used as the safe
/// limit of the loop in [`Scene::block`].
const DELTA_MAXIMUM_ADJUSTMENT: f64 = 1.5;

//
// 1. The output, and an output that records `.wav` (for tests)
//

/// Output format: rate (Hz) and number of channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    /// Samples per second.
    pub rate: u32,
    /// 1 = mono, 2 = stereo.
    pub channels: u16,
}

impl Format {
    /// The original's format: the primary buffer of `sound.dll` is 44 100 Hz, stereo, 16 bits
    /// (`0x100022c8`).
    pub const FROM_ORIGINAL: Format = Format {
        rate: audio_race::PRIMARY_BUFFER_RATE,
        channels: 2,
    };

    /// The usual default today (also the `cpal` default).
    pub const CD: Format = Format {
        rate: 48_000,
        channels: 2,
    };

    /// A format with these numbers.
    pub const fn new(rate: u32, channels: u16) -> Self {
        Format { rate, channels }
    }

    /// How many samples per block make `ms` milliseconds.
    pub fn samples_per_block(&self, ms: u32) -> usize {
        (self.rate as u64 * ms as u64 / 1000) as usize
    }
}

/// The sound output: where the blocks of samples go (a sound card, a file or nowhere).
pub trait Output {
    /// The format (rate and channels) this output accepts.
    fn format(&self) -> Format;

    /// Delivers a block of interleaved samples. Returns how many were accepted.
    fn write(&mut self, samples: &[i16]) -> usize;
}

/// An [`Output`] that records everything it receives, for tests and listening tools.
/// [`WavOutput::wav`] gives a valid `.wav`.
#[derive(Debug, Clone, PartialEq)]
pub struct WavOutput {
    format: Format,
    samples: Vec<i16>,
}

impl WavOutput {
    /// An output that records in the given `format`.
    pub fn new(format: Format) -> Self {
        WavOutput {
            format,
            samples: Vec::new(),
        }
    }

    /// Everything received so far (interleaved).
    pub fn samples(&self) -> &[i16] {
        &self.samples
    }

    /// How many samples were received.
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Whether nothing was received yet.
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Forgets what was received (keeps the format).
    pub fn clear(&mut self) {
        self.samples.clear();
    }

    /// The bytes of a RIFF WAVE with the recording.
    pub fn wav(&self) -> Vec<u8> {
        audio_mix::wav_bytes(&self.samples, self.format.rate, self.format.channels)
    }

    /// Writes the `.wav` to a file.
    pub fn write_file(&self, path: impl AsRef<Path>) -> std::io::Result<()> {
        std::fs::write(path, self.wav())
    }

    /// Peak (absolute value) of the recording.
    pub fn peak(&self) -> i32 {
        self.samples
            .iter()
            .map(|s| (*s as i32).abs())
            .max()
            .unwrap_or(0)
    }

    /// RMS of the recording.
    pub fn rms(&self) -> f64 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let sum: f64 = self
            .samples
            .iter()
            .map(|s| (*s as f64) * (*s as f64))
            .sum();
        (sum / self.samples.len() as f64).sqrt()
    }
}

impl Output for WavOutput {
    fn format(&self) -> Format {
        self.format
    }

    fn write(&mut self, samples: &[i16]) -> usize {
        self.samples.extend_from_slice(samples);
        samples.len()
    }
}

//
// 2. Volume, gain and units
//

/// Initial volume of a voice: `0x4000`.
pub const FULL_SAMPLE_VOLUME: i32 = 0x4000;

/// Scale between a world unit (`E`) and a sound unit (`u`): the sound distance is measured in `u =
/// E / 4096`.
pub const SOUND_UNITS_PER_WORLD_UNIT: f32 = 4096.0;

/// Converts a world position into a sound position.
pub fn sound_position(in_world_units: Vec3, scale: f32) -> Vec3 {
    [
        in_world_units[0] * scale,
        in_world_units[1] * scale,
        in_world_units[2] * scale,
    ]
}

/// The listener is the camera (`0x451641`–`0x451682`). `position` is in sound units (see
/// [`sound_position`]) and `right` is the unit vector to its right, which decides the pan.
pub fn camera_listener(position: Vec3, right: Vec3, front: Vec3) -> Listener {
    Listener::at(position).with_right(right).with_front(front)
}

// ---------------------------------------------------------------------------
// 3. The engine: its speed → o pitch
// ---------------------------------------------------------------------------

/// Minimum engine pitch: `0xac4` = 2756 Hz (`0x47d912`).
pub const ENGINE_MINIMUM_STOP: i32 = 0xac4;

/// Divisor of the pitch rule: `car+0x20e0` (top of the red zone, in rpm; field 22 of the `.car`),
/// read by the `IDIV` at `0x47d8fc`.
pub const ENGINE_CUT: i32 = 8_600;

/// Gain of an example voice (`mid_1`, sample 4 of the `.sam`), for the tests and the examples: the
/// line through the two points measured in the running game (750 rpm → 28 383 Hz and 8600 rpm →
/// 48 097 Hz). **Not used in the game:** [`CarEngine`] reads the slope of each voice from the sample
/// table at the end of the `.trk` (`DAT_004b1078`, filled by `FUN_00429a50`). See
/// [`affine_engine_frequency`].
pub const VOICE_1_GAIN: i32 = 21_597;
/// Offset (Hz) of the same example voice (see [`VOICE_1_GAIN`]); in the game, the base of the
/// record.
pub const VOICE_1_STOP: i32 = 26_500;

/// The engine pitch rule, affine in the rpm with a 2756 Hz minimum (`FUN_0047d270`,
/// `0x47d8e9`–`0x47d91a`):
///
/// ```text
/// hz = (gain × |rpm|) / cut + offset
/// hz = max(hz, 2756)
/// ```
pub fn affine_engine_frequency(gain: i32, stop: i32, regime: i32, cut: i32) -> i32 {
    if cut <= 0 {
        return ENGINE_MINIMUM_STOP;
    }
    // Delegates to the pure rule of `lm24_data` (`FUN_0047d270`).
    lm24_data::engine_audio::engine_frequency(regime, gain, stop, cut)
}

/// The engine pitch for an rpm: the affine rule, then the delta adjustment ("doppler") and the
/// environment factor.
pub fn engine_frequency(
    gain: i32,
    stop: i32,
    regime: i32,
    cut: i32,
    delta_adjustment: f32,
    environment: u32,
) -> u32 {
    let hz = affine_engine_frequency(gain, stop, regime, cut) as f32;
    let with_delta = audio_race::valid_frequency((hz * delta_adjustment) as i32);
    audio_race::frequency_with_environment(with_delta as i32, environment)
}

/// Default engine sample in `LeMans.sam`: number 4 (`mid_1`).
pub const ENGINE_PER_DEFAULT: usize = 4;

/// Candidate engine samples (see [`ENGINE_PER_DEFAULT`]).
pub const CANDIDATE_ENGINE: &[usize] = &[4, 5, 10, 11, 12];

/// Distance (sound units) above which a level script emitter no longer plays: 42 900 (`0xA794`,
/// `FUN_00429990`).
pub const EMITTER_MAXIMUM_DISTANCE: f32 = 42_900.0;

/// Top of the speed `+0x262c` seen in the game. It is the speed, not the rpm used by the pitch.
pub const REGIME_IN_MEASURED_TOP: i32 = 26_000;

/// The engine of a car: a loop tied to the rpm. Holds the sample, the rpm and the link between rpm
/// and pitch. The cursor is the reading point in the sample; with [`Engine::repeat`] it wraps at
/// the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Engine {
    /// The sample (16-bit PCM, as in the `.sam`).
    pub samples: Vec<i16>,
    /// Natural rate of the sample (Hz), used when the pitch is "leave alone" (`frequency == 0`).
    pub origin_rate: u32,
    /// Number of the sample in `LeMans.sam`; selects the row of the DLL table (see
    /// [`audio_race::sample`]).
    pub index: usize,
    /// Field `0x4b1080` of the table (the gain; the slope of the `.trk` record).
    pub gain: i32,
    /// Field `0x4b1084` of the table (the Hz offset; the base of the record).
    pub stop: i32,
    /// Divisor of the rule (`+0x20e0` of the car, in rpm).
    pub maximum: i32,
    /// Volume of this sample (0..[`FULL_SAMPLE_VOLUME`]).
    pub sample_volume: i32,
    /// `true` if the sound repeats (`+0x0c` of the DLL table).
    pub repeat: bool,
    /// `true` if the pitch takes the delta adjustment ("doppler"; `+0x10`).
    pub use_adjustment: bool,
    /// Reference distance of the attenuation (`+0x18` of the DLL table).
    pub reference_distance: f32,
    /// Current engine rpm (`car+0x2524`), not the speed `+0x262c`.
    pub regime: i32,
    /// Reading point, in source samples.
    pub cursor: f64,
    /// Last distance to the listener; its change gives the "doppler". **Improvement over the
    /// original**: `sound.dll` only applies the adjustment on `PlaySample`; here a voice without a
    /// request measures it between blocks ([`Self::delta_adjustment`]).
    pub last_distance: f32,
    /// Pitch adjustment of the last request (`_DAT_10019208`, `FUN_10003500`; `1.0` without
    /// `+0x10`). `None` = measured between blocks from the distance ([`Self::delta_adjustment`]).
    pub request_adjustment: Option<f32>,
    /// Everything was played (only without repeat).
    pub finished: bool,
}

impl Engine {
    /// The gain of the example voice ([`VOICE_1_GAIN`]).
    pub fn gain_per_default() -> i32 {
        VOICE_1_GAIN
    }

    /// The offset of the example voice ([`VOICE_1_STOP`]).
    pub fn stop_per_default() -> i32 {
        VOICE_1_STOP
    }

    /// An engine from a sample already read, with the cut (`+0x20e0`) in rpm and the rest from the
    /// DLL table for the given `index`. `gain`/`stop` start with the example voice
    /// ([`VOICE_1_GAIN`]); [`CarEngine`] puts in those of the `.trk` record.
    pub fn new(samples: Vec<i16>, origin_rate: u32, index: usize, maximum: i32) -> Self {
        let line = audio_race::sample(index);
        Engine {
            samples,
            origin_rate,
            index,
            gain: Engine::gain_per_default(),
            stop: Engine::stop_per_default(),
            maximum: maximum.max(1),
            sample_volume: FULL_SAMPLE_VOLUME,
            repeat: line.map(|a| a.repeat).unwrap_or(true),
            use_adjustment: line.map(|a| a.use_adjustment).unwrap_or(true),
            reference_distance: line
                .map(|a| a.reference_distance)
                .unwrap_or(audio_race::DEFAULT_REFERENCE_DISTANCE),
            regime: 0,
            cursor: 0.0,
            last_distance: 0.0,
            request_adjustment: None,
            finished: false,
        }
    }

    /// An engine from the real bank (`LeMans.sam`), sample `index`. `None` if the index does not
    /// exist or the sample is not 16-bit PCM.
    pub fn from_bank(bank: &SampleBank, index: usize, maximum: i32) -> Option<Self> {
        let (samples, rate) = bank_samples(bank, index)?;
        Some(Engine::new(samples, rate, index, maximum))
    }

    /// The rate the sample plays at now: the natural rate when the frequency is `0`, otherwise the
    /// requested one.
    pub fn touch_rate(&self) -> u32 {
        let hz = self.frequency(1.0, 0);
        if hz == 0 {
            self.origin_rate
        } else {
            hz
        }
    }

    /// The frequency (Hz) this engine asks for at the current rpm, with the given delta adjustment
    /// and environment. Never returns `0` (the rule has a minimum, [`ENGINE_MINIMUM_STOP`]).
    pub fn frequency(&self, delta_adjustment: f32, environment: u32) -> u32 {
        engine_frequency(
            self.gain,
            self.stop,
            self.regime,
            self.maximum,
            delta_adjustment,
            environment,
        )
    }

    /// The delta adjustment ("doppler") for distance `now`, compared with the last one. `1.0`
    /// without a previous reading, without change, or if the sound does not use it. **Improvement
    /// over the original** (the original only adjusts on `PlaySample`, from the `p2` of
    /// `SetSoundPos`).
    pub fn delta_adjustment(&self, now: f32) -> f32 {
        if !self.use_adjustment || self.last_distance == 0.0 {
            return 1.0;
        }
        let delta = (now - self.last_distance).round() as i32;
        audio_race::delta_adjustment(delta, audio_race::DISTANCE_FACTOR)
    }

    /// Whether it is ready to be mixed.
    pub fn ready(&self) -> bool {
        !self.finished && !self.samples.is_empty() && self.touch_rate() > 0
    }

    /// The mixer voice for this block, with pitch, gain and position resolved.
    fn how_voice(
        &self,
        position: Vec3,
        listener: &Listener,
        master_volume: f32,
        environment: u32,
    ) -> Option<Voice<'_>> {
        if !self.ready() {
            return None;
        }
        let distance = audio_mix::distance(position, listener.position);
        let adjustment = self
            .request_adjustment
            .unwrap_or_else(|| self.delta_adjustment(distance));
        let hz = self.frequency(adjustment, environment);
        let rate = if hz == 0 { self.origin_rate } else { hz };
        if rate == 0 {
            return None;
        }
        let mut voice = Voice::new(
            &self.samples,
            rate,
            audio_race::voice_gain(
                self.sample_volume,
                audio_mix::distance_attenuation(distance, self.reference_distance),
                master_volume,
                environment,
            ),
        )
        .at(position, *listener)
        // The attenuation is already in the gain.
        .with_reference_distance(f32::INFINITY);
        voice.cursor = self.cursor;
        Some(voice)
    }
}

/// Reads a sample of the bank (`LeMans.sam`) as 16-bit PCM. Returns `(samples, origin_rate)`, or
/// `None` if the index or the data are not valid.
pub fn bank_samples(bank: &SampleBank, index: usize) -> Option<(Vec<i16>, u32)> {
    let wave = bank.waves().get(index)?;
    let format = wave.format?;
    if format.bits_per_sample != 16 {
        return None;
    }
    let bytes = bank.bytes();
    let end = wave.data_offset.checked_add(wave.data_len)?;
    if end > bytes.len() {
        return None;
    }
    Some((
        audio_mix::pcm16_le_samples(&bytes[wave.data_offset..end]),
        format.sample_rate,
    ))
}

/// The sample of table id `id` (record at the end of the `.trk` → WAV of `LeMans.sam` by offset):
/// `(16-bit PCM, natural rate)`.
pub fn sample_of_id(
    bank: &SampleBank,
    table: &SampleTable,
    id: usize,
) -> Option<(Vec<i16>, u32)> {
    let record = table.record(id)?;
    let index = bank
        .waves()
        .iter()
        .position(|w| w.offset == record.offset as usize)?;
    bank_samples(bank, index)
}

//
// 3. The engine of ONE car: 3 voices, its `SAMPLESET`
//

/// The counter `+0x34` of a voice stopped by `sound_DoSound` (`0x10002b30`).
const STOP_VOICE: u8 = 3;

/// Pitch adjustment of a `sound_PlaySample` (`0x10002e81..0x10002e92`): with `+0x10` of the sample
/// it is `FUN_10003500` ([`audio_race::delta_adjustment`]), otherwise `1.0`.
pub fn request_adjustment(use_adjustment: bool, p2: i32) -> f32 {
    if use_adjustment {
        audio_race::delta_adjustment(p2, audio_race::DISTANCE_FACTOR)
    } else {
        1.0
    }
}

/// The engine of a car (`FUN_0047d270`): the 3 voices of its `SAMPLESET` (`car+0x2658`), samples
/// `3n`, `3n+1`, `3n+2` of the `.trk` table. Each voice is an [`Engine`] with its own pitch; the
/// rpm bands and the throttle decide which are requested and at what volume.
#[derive(Debug, Clone, PartialEq)]
pub struct CarEngine {
    /// Car identifier in the race (0 = the player).
    pub id: usize,
    /// O `SAMPLESET` (`car+0x2658`).
    pub set: u8,
    /// The 3 voices (`voices[k]` = sample `set·3 + k`).
    pub voices: [Engine; 3],
    /// `+0x04` of the 3 records: maximum volume of each voice.
    pub gains: [i32; 3],
    /// Thresholds of the rpm bands.
    pub thresholds: RegimeThresholds,
    /// `car+0x20e0`: the pitch divisor.
    pub rpm_reference: i32,
    /// `car+0x2524` — the engine speed.
    pub rpm: i32,
    /// `car+0x24f8`: the throttle (0..0x1000); 0 during a gear change.
    pub throttle: i32,
    /// `car+0x2090 > 0`.
    pub live: bool,
    /// Car position (sound units, [`sound_position`]).
    pub position: Vec3,
    /// The last mix computed.
    pub mix: engine_audio::EngineMix,
    /// `false` = the car is silent (for example `+0x512 != 0`).
    pub active: bool,
    /// Counter `+0x34` of each of the 3 voices in `sound.dll` (like
    /// [`PlayingVoice::without_request`]): a `sound_PlaySample` with volume `!= 0` resets it, each
    /// [`Scene::do_sound`] adds 1, and past 2 the voice stops.
    pub without_request: [u8; 3],
    /// The `p2` of the `sound_SetSoundPos` that precedes this car's requests (`FUN_0047d270`).
    pub p2: i32,
}

impl CarEngine {
    /// Builds the engine from the 3 voices.
    pub fn new(
        id: usize,
        set: u8,
        mut voices: [Engine; 3],
        gains: [i32; 3],
        thresholds: RegimeThresholds,
        rpm_reference: i32,
    ) -> Self {
        for v in voices.iter_mut() {
            v.maximum = rpm_reference.max(1);
            v.sample_volume = 0;
        }
        CarEngine {
            id,
            set,
            voices,
            gains,
            thresholds,
            rpm_reference: rpm_reference.max(1),
            rpm: 0,
            throttle: 0,
            live: true,
            position: [0.0; 3],
            mix: engine_audio::EngineMix {
                volumes: [0; 3],
                emit_voice2: true,
            },
            active: true,
            without_request: [STOP_VOICE; 3],
            p2: 0,
        }
    }

    /// Opens the 3 voices of set `set` from the real bank (`LeMans.sam`) through the `.trk` table.
    /// `None` if the table or the bank lacks them.
    pub fn from_bank(
        bank: &SampleBank,
        table: &SampleTable,
        id: usize,
        set: u8,
        thresholds: RegimeThresholds,
        rpm_reference: i32,
    ) -> Option<Self> {
        let ids = engine_audio::set_ids(set);
        let mut voices: Vec<Engine> = Vec::with_capacity(3);
        let mut gains = [0i32; 3];
        for (k, sample_id) in ids.into_iter().enumerate() {
            let record = table.record(sample_id)?;
            let index_in_bank = bank
                .waves()
                .iter()
                .position(|w| w.offset == record.offset as usize)?;
            let (samples, rate) = bank_samples(bank, index_in_bank)?;
            // `Engine::index` is the table id (decides `repeat` and the reference distance).
            let mut voice = Engine::new(samples, rate, sample_id, rpm_reference);
            voice.gain = record.slope;
            voice.stop = record.base;
            gains[k] = record.gain;
            voices.push(voice);
        }
        let voices: [Engine; 3] = voices.try_into().ok()?;
        Some(CarEngine::new(
            id,
            set,
            voices,
            gains,
            thresholds,
            rpm_reference,
        ))
    }

    /// Sets the car state for this frame (rpm `+0x2524`, throttle `+0x24f8`, position): the 3
    /// `sound_PlaySample` of `FUN_0047d270`. Only a requested voice (volume `!= 0`; voice 2 only
    /// with `v0 == 0`) is updated.
    pub fn set(&mut self, rpm: i32, throttle: i32, position: Vec3) {
        self.set_with(rpm, throttle, position, |_, _| true);
    }

    /// [`Self::set`] with the gate of `sound_PlaySample`: `play(k, id)` tells whether the requested
    /// voice `k` (sample `id`) has a slot.
    fn set_with(
        &mut self,
        rpm: i32,
        throttle: i32,
        position: Vec3,
        mut play: impl FnMut(usize, u32) -> bool,
    ) {
        self.rpm = rpm;
        self.throttle = throttle;
        self.position = position;
        self.mix =
            engine_audio::voice_volumes(rpm, throttle, self.gains, &self.thresholds, self.live);
        for (k, v) in self.voices.iter_mut().enumerate() {
            let requested = self.mix.volumes[k] != 0 && (k < 2 || self.mix.emit_voice2);
            if requested && play(k, v.index as u32) {
                v.regime = rpm;
                v.maximum = self.rpm_reference;
                v.sample_volume = self.mix.volumes[k];
                v.request_adjustment = Some(request_adjustment(v.use_adjustment, self.p2));
                self.without_request[k] = 0;
            }
        }
    }

    /// Whether voice `k` is playing (it did not stop for lack of requests).
    pub fn playing_voice(&self, k: usize) -> bool {
        self.without_request[k] < STOP_VOICE
    }

    /// The pitch (Hz) `FUN_0047d270` computes for each voice at the car's rpm, without doppler or
    /// environment.
    pub fn frequencies(&self) -> [u32; 3] {
        self.voices.each_ref().map(|v| {
            engine_frequency(v.gain, v.stop, self.rpm, self.rpm_reference, 1.0, 0)
        })
    }
}

//
// 4. The scene voices (commentary, effects, ambient)
//

/// A voice of the scene: a sample playing somewhere, with its state. Used for the commentary
/// ([`PlayingVoice::from_cav`]) and the effects; the engine ([`Engine`]) is the special case with
/// an rpm.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayingVoice {
    /// The sample (16-bit PCM).
    pub samples: Vec<i16>,
    /// Natural rate of the sample (Hz).
    pub origin_rate: u32,
    /// Volume of the sample (0..[`FULL_SAMPLE_VOLUME`]).
    pub sample_volume: i32,
    /// Where it is (sound units), when positional.
    pub position: Vec3,
    /// Reference distance of the attenuation (`+0x18` of the table).
    pub reference_distance: f32,
    /// Whether it repeats (`+0x0c` of the DLL table).
    pub repeat: bool,
    /// Whether it takes the delta adjustment ("doppler", `+0x10` of the table).
    pub use_adjustment: bool,
    /// Requested frequency (Hz). `0` = the natural rate of the sample.
    pub frequency: u32,
    /// Goes straight to the listener, without position or attenuation (the commentary and the
    /// day/night sound).
    pub in_heard: bool,
    /// Reading point, in source samples.
    pub cursor: f64,
    /// Last distance to the listener (for the delta adjustment; **improvement over the original**).
    pub last_distance: f32,
    /// Everything was played (only without repeat).
    pub finished: bool,
    /// `(handle, id)` of an effect requested as `sound_PlaySample(handle, id, ..)`: a second
    /// request with the same key reuses this voice, as `sound.dll` does.
    pub key: Option<(usize, u32)>,
    /// Counter `+0x34` of the voice in `sound.dll`: `sound_PlaySample` resets it and each
    /// `sound_DoSound` ([`Scene::do_sound`]) adds 1; past 2 a repeating voice stops.
    pub without_request: u8,
    /// Pitch adjustment of the last request (`_DAT_10019208`; `1.0` without `+0x10`). `None` =
    /// measured between blocks ([`Self::delta_adjustment`]).
    pub request_adjustment: Option<f32>,
}

impl PlayingVoice {
    /// A voice at the ear (no position, no attenuation, centred), with the requested frequency and
    /// full volume.
    pub fn in_heard(samples: Vec<i16>, origin_rate: u32, frequency: u32) -> Self {
        PlayingVoice {
            samples,
            origin_rate,
            sample_volume: FULL_SAMPLE_VOLUME,
            position: [0.0, 0.0, 0.0],
            reference_distance: f32::INFINITY,
            repeat: false,
            use_adjustment: false,
            frequency,
            in_heard: true,
            cursor: 0.0,
            last_distance: 0.0,
            finished: false,
            key: None,
            without_request: 0,
            request_adjustment: None,
        }
    }

    /// A positional voice, at a place of the world (sound units). Reference distance and loop come
    /// from the DLL table for the `.sam` `index`.
    pub fn positional(
        samples: Vec<i16>,
        origin_rate: u32,
        frequency: u32,
        position: Vec3,
        index: usize,
    ) -> Self {
        let line = audio_race::sample(index);
        PlayingVoice {
            samples,
            origin_rate,
            sample_volume: FULL_SAMPLE_VOLUME,
            position,
            reference_distance: line
                .map(|a| a.reference_distance)
                .unwrap_or(audio_race::DEFAULT_REFERENCE_DISTANCE),
            repeat: line.map(|a| a.repeat).unwrap_or(false),
            use_adjustment: line.map(|a| a.use_adjustment).unwrap_or(false),
            frequency,
            in_heard: false,
            cursor: 0.0,
            last_distance: 0.0,
            finished: false,
            key: None,
            without_request: 0,
            request_adjustment: None,
        }
    }

    /// A `.cav` line from the raw bytes (16-bit mono PCM without header) at [`cav::CAV_RATE`] (22
    /// 050 Hz), straight to the listener.
    pub fn from_cav(bytes: &[u8]) -> Self {
        PlayingVoice::from_cav_samples(audio_mix::pcm16_le_samples(bytes))
    }

    /// The same line, already as samples (see [`Commentary::next`]).
    pub fn from_cav_samples(samples: Vec<i16>) -> Self {
        PlayingVoice::in_heard(samples, cav::CAV_RATE, 0)
    }

    /// The rate the sample plays at (natural if the frequency is `0`).
    pub fn touch_rate(&self) -> u32 {
        if self.frequency == 0 {
            self.origin_rate
        } else {
            self.frequency
        }
    }

    /// Whether it is ready to be mixed.
    pub fn ready(&self) -> bool {
        !self.finished && !self.stop() && !self.samples.is_empty() && self.touch_rate() > 0
    }

    /// A requested loop that [`Scene::do_sound`] stopped (`Stop`, `FUN_10003800`): it stays in the
    /// scene with its cursor, waiting for the next request.
    pub fn stop(&self) -> bool {
        self.key.is_some() && self.repeat && self.without_request >= STOP_VOICE
    }

    /// The delta adjustment ("doppler") for distance `now` (**improvement over the original**: the
    /// original only adjusts on `PlaySample`).
    pub fn delta_adjustment(&self, now: f32) -> f32 {
        if !self.use_adjustment || self.in_heard || self.last_distance == 0.0 {
            return 1.0;
        }
        let delta = (now - self.last_distance).round() as i32;
        audio_race::delta_adjustment(delta, audio_race::DISTANCE_FACTOR)
    }

    /// Whether it is within the emitter range ([`EMITTER_MAXIMUM_DISTANCE`]).
    pub fn inside_range(&self, listener: &Listener) -> bool {
        self.in_heard
            || audio_mix::distance(self.position, listener.position) < EMITTER_MAXIMUM_DISTANCE
    }

    /// The listener of this voice (a voice at the ear is its own listener, so it has no attenuation
    /// or pan).
    fn voice_listener(&self, listener: &Listener) -> (Listener, f32) {
        if self.in_heard {
            (Listener::at(self.position), 0.0)
        } else {
            (
                *listener,
                audio_mix::distance(self.position, listener.position),
            )
        }
    }

    /// The effective frequency (with the delta adjustment).
    fn frequency_with_delta(&self, distance: f32) -> u32 {
        let adjustment = self
            .request_adjustment
            .unwrap_or_else(|| self.delta_adjustment(distance));
        // The adjustment applies to the requested frequency, before `SetFrequency`.
        let requested = audio_race::valid_frequency((self.frequency as f32 * adjustment) as i32);
        if requested == 0 && self.frequency != 0 {
            // The adjustment must not turn a "play" into a "leave alone".
            audio_race::valid_frequency(self.frequency as i32)
        } else {
            requested
        }
    }

    /// The mixer voice for this block. `gain_in_heard` is the gain of voices straight to the
    /// listener ([`Scene::gain_in_heard`]).
    fn how_voice<'a>(
        &'a self,
        listener: &Listener,
        master_volume: f32,
        environment: u32,
        gain_in_heard: f32,
    ) -> Option<Voice<'a>> {
        if !self.ready() {
            return None;
        }
        let (listener, distance) = self.voice_listener(listener);
        let hz = self.frequency_with_delta(distance);
        let rate = if hz == 0 { self.origin_rate } else { hz };
        if rate == 0 {
            return None;
        }
        let mut voice = Voice::new(
            &self.samples,
            rate,
            if self.in_heard {
                gain_in_heard
            } else {
                audio_race::voice_gain(
                    self.sample_volume,
                    audio_mix::distance_attenuation(distance, self.reference_distance),
                    master_volume,
                    environment,
                )
            },
        )
        .at(self.position, listener)
        // The attenuation is already in the gain.
        .with_reference_distance(f32::INFINITY);
        voice.cursor = self.cursor;
        Some(voice)
    }
}

//
// 5. The scene: voices over time → blocks of samples
//

/// A slot of table `0x10019400` of `sound.dll` (0x44 B): the buffer of a voice requested by
/// `sound_PlaySample`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceSlot {
    /// `+0x00`: the sample id.
    pub id: u32,
    /// `+0x38`: the handle of the requester.
    pub handle: usize,
    /// `+0x2c`: playing. Set by `FUN_10003790` (`Play`); cleared by `sound_DoSound` and the pause.
    pub active: bool,
    /// `+0x34`: `DoSound` calls since the last request (only for repeating samples).
    pub without_request: u8,
    /// `+0x0c` of the sample: repeats.
    pub repeat: bool,
}

/// What `sound_PlaySample` did with a request ([`SlotTable::request`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceRequest {
    /// The slot of the same `(handle, id)` (first loop, `0x10002db6`).
    Same,
    /// A stopped slot with the same `id` moved from this handle to the new one (second loop,
    /// `0x10002dec`): same buffer, so a loop resumes where the other left it.
    Inherited(usize),
    /// A new slot (`0x10003075`: still below the limit).
    New,
    /// Full: a stopped slot of `(handle, id)` was released and got the new sample (third loop,
    /// `0x100031d9`).
    Reused(usize, u32),
    /// Full and everything playing: the request does not play (`sound.dll` does not cut playing
    /// voices).
    DoNotPlay,
}

/// The voice table of `sound.dll` (`0x10019400`, `DAT_1000f1f8` slots created), shared by engines
/// and effects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotTable {
    /// `DAT_100193f0` = `+0x20c68`, the *Channels* option. `None` = no limit (*Unlimited*,
    /// improvement over the original).
    pub limit: Option<usize>,
    pub slots: Vec<VoiceSlot>,
}

impl SlotTable {
    /// `sound_PlaySample` (`0x10002d60`), the choice of the slot. Volume 0 and the pause already
    /// returned.
    pub fn request(&mut self, handle: usize, id: u32, repeat: bool) -> VoiceRequest {
        let new = VoiceSlot {
            id,
            handle,
            active: true,
            without_request: 0,
            repeat,
        };
        if let Some(s) = self.slots.iter_mut().find(|s| s.handle == handle && s.id == id) {
            *s = new;
            return VoiceRequest::Same;
        }
        if let Some(s) = self.slots.iter_mut().find(|s| s.id == id && !s.active) {
            let before = s.handle;
            *s = new;
            return VoiceRequest::Inherited(before);
        }
        if self.limit.is_none_or(|n| self.slots.len() < n) {
            self.slots.push(new);
            return VoiceRequest::New;
        }
        if let Some(s) = self.slots.iter_mut().find(|s| !s.active) {
            let (h, i) = (s.handle, s.id);
            *s = new;
            return VoiceRequest::Reused(h, i);
        }
        VoiceRequest::DoNotPlay
    }

    /// `sound_DoSound` (`0x10002b30`): frees the non-repeating samples that ended
    /// (`finished(handle, id)`) and the loops without a request for more than 2 calls.
    pub fn do_sound(&mut self, finished: impl Fn(usize, u32) -> bool) {
        for s in self.slots.iter_mut().filter(|s| s.active) {
            if !s.repeat {
                s.active = !finished(s.handle, s.id);
            } else if s.without_request < 2 {
                s.without_request += 1;
            } else {
                s.active = false;
            }
            if !s.active {
                s.without_request = STOP_VOICE;
            }
        }
    }

    /// `sound_Pause(1)` (`0x10003590`): everything stopped (`+0x2c = 0`), slots keep their owner.
    pub fn stop_everything(&mut self) {
        for s in self.slots.iter_mut() {
            s.active = false;
        }
    }
}

/// The sound scene of the race. Each cycle the host updates it (rpm, listener, car position), calls
/// [`Scene::block`] and hands the result to an [`Output`].
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Output rate and channels.
    pub format: Format,
    /// The listener is the camera ([`camera_listener`]).
    pub listener: Listener,
    /// Position of the player's car (source of the engine sound), in sound units.
    pub car_position: Vec3,
    /// The engine of the player's car (the loop). `None` = no engine playing.
    pub engine: Option<Engine>,
    /// The engines per car (3 voices each). A voice plays if the game requested it less than 3
    /// `DoSound` ago ([`CarEngine::without_request`]); the caller chooses the nearest cars.
    pub cars: Vec<CarEngine>,
    /// The other voices (commentary, effects, emitters).
    pub voices: Vec<PlayingVoice>,
    /// The environment (0/1, `sound_SetEnvironment`): with 1 the pitch is multiplied by 0.95
    /// (`0x100038dc`) and the volume by 1.1 (`0x10003840`). The original sets it to 1 when the
    /// camera is in region 14 or 15 of the track.
    pub environment: u32,
    /// Master volume (0.0 = silence, 1.0 = full): the argument of `sound_SetVolume`.
    pub master_volume: f32,
    /// Gain of the voices straight to the listener ([`PlayingVoice::in_heard`]): the race
    /// commentator ([`audio_race::commentator_gain`]) and the menu sounds
    /// ([`audio_race::menu_gain`]).
    pub gain_in_heard: f32,
    /// The effect samples by table id (`0x2e`, `0x2f`, `0x20`, `0x30`, `0x31`): `(PCM, natural
    /// rate)`, filled by [`Scene::log_effect`].
    pub effect_samples: BTreeMap<u32, (Vec<i16>, u32)>,
    /// The `p2` of the last `sound_SetSoundPos` (`DAT_10019248`): the distance change used by the
    /// next requests to adjust the pitch ([`request_adjustment`]).
    pub p2: i32,
    /// The slots of `sound.dll`: who has a buffer to play, and the limit of *Channels*.
    pub slots: SlotTable,
}

impl Scene {
    /// The cursor of voice `(handle, id)`: an engine ([`Scene::cars`]) or an effect.
    fn voice_cursor(&self, handle: usize, id: u32) -> Option<f64> {
        let from_engine = self
            .cars
            .iter()
            .filter(|c| c.id == handle)
            .flat_map(|c| c.voices.iter())
            .find(|v| v.index as u32 == id)
            .map(|v| v.cursor);
        from_engine.or_else(|| {
            let key = Some((handle, id));
            self.voices.iter().find(|v| v.key == key).map(|v| v.cursor)
        })
    }

    /// The 3 `sound_PlaySample` of the engine of car `id` ([`CarEngine::set`]) through the slot
    /// table. `false` if the car has no engine in the scene.
    pub fn set_car(
        &mut self,
        id: usize,
        rpm: i32,
        throttle: i32,
        position: Vec3,
    ) -> bool {
        let Some(i) = self.cars.iter().position(|c| c.id == id) else {
            return false;
        };
        let mut requests: Vec<(usize, u32, VoiceRequest)> = Vec::new();
        let slots = &mut self.slots;
        self.cars[i].set_with(rpm, throttle, position, |k, sample| {
            // The engine samples (`0..29`) all repeat.
            let p = slots.request(id, sample, true);
            requests.push((k, sample, p));
            p != VoiceRequest::DoNotPlay
        });
        for (k, sample, p) in requests {
            match p {
                VoiceRequest::Same | VoiceRequest::DoNotPlay => {}
                VoiceRequest::Inherited(from) => {
                    self.cars[i].voices[k].cursor =
                        self.voice_cursor(from, sample).unwrap_or(0.0);
                }
                VoiceRequest::New => self.cars[i].voices[k].cursor = 0.0,
                VoiceRequest::Reused(h, old) => {
                    self.cars[i].voices[k].cursor = 0.0;
                    self.release_effect(h, old);
                }
            }
        }
        true
    }

    /// The buffer of effect `(handle, id)` changed owner: the voice leaves the scene.
    fn release_effect(&mut self, handle: usize, id: u32) {
        self.voices.retain(|v| v.key != Some((handle, id)));
    }

    /// An empty scene (no engine, no voices), with the listener at the origin.
    pub fn new(format: Format) -> Self {
        Scene {
            format,
            listener: Listener::default(),
            car_position: [0.0, 0.0, 0.0],
            engine: None,
            cars: Vec::new(),
            voices: Vec::new(),
            environment: 0,
            master_volume: 1.0,
            gain_in_heard: 1.0,
            effect_samples: BTreeMap::new(),
            p2: 0,
            slots: SlotTable::default(),
        }
    }

    /// Registers the sample of effect `id` (PCM + natural rate).
    pub fn log_effect(&mut self, id: u32, samples: Vec<i16>, rate: u32) {
        self.effect_samples.insert(id, (samples, rate));
    }

    /// `sound_PlaySample(handle, id, volume, pitch)` of an effect, at `position` (sound units, that
    /// of the car). The 1/d attenuation, the doppler, the loop and the reference distance come from
    /// the DLL table for `id`.
    pub fn play_effect(
        &mut self,
        handle: usize,
        id: u32,
        volume: i32,
        pitch: i32,
        position: Vec3,
        restart: bool,
    ) -> bool {
        // `0x10002d84`: with volume 0 `sound_PlaySample` returns without playing or resetting
        // `+0x34`.
        if volume == 0 {
            return false;
        }
        if !self.effect_samples.contains_key(&id) {
            return false;
        }
        let key = Some((handle, id));
        let frequency = pitch.max(0) as u32;
        let p2 = self.p2;
        let repeat = audio_race::sample(id as usize).is_some_and(|a| a.repeat);
        // The cursor of an inherited loop; everything else starts from the beginning.
        let mut cursor = 0.0;
        match self.slots.request(handle, id, repeat) {
            VoiceRequest::DoNotPlay => return false,
            VoiceRequest::Same | VoiceRequest::New => {}
            VoiceRequest::Inherited(from) => {
                if repeat {
                    cursor = self.voice_cursor(from, id).unwrap_or(0.0);
                }
                self.release_effect(from, id);
            }
            VoiceRequest::Reused(h, old) => self.release_effect(h, old),
        }
        if let Some(v) = self.voices.iter_mut().find(|v| v.key == key) {
            v.sample_volume = volume;
            v.frequency = frequency;
            v.position = position;
            v.request_adjustment = Some(request_adjustment(v.use_adjustment, p2));
            v.without_request = 0;
            // `FUN_10003790`: without repeat, `SetCurrentPosition(0)` and `Play`; with repeat only
            // `Play` (a stopped loop resumes where it was).
            if !v.repeat && (restart || v.finished) {
                v.cursor = 0.0;
                v.finished = false;
            }
            return true;
        }
        let Some((samples, rate)) = self.effect_samples.get(&id) else {
            return false;
        };
        let mut v = PlayingVoice::positional(samples.clone(), *rate, frequency, position, id as usize);
        v.sample_volume = volume;
        v.cursor = cursor;
        v.key = key;
        v.request_adjustment = Some(request_adjustment(v.use_adjustment, p2));
        self.voices.push(v);
        true
    }

    /// `sound_DoSound` (`0x10002b30`), once per game frame, after the sound requests. For each
    /// voice requested by `PlaySample` (with `key`):
    /// * without repeat, it leaves when the sample ends;
    /// * with repeat, `+0x34` adds 1 and past 2 the voice stops (`Stop`), keeping its cursor.
    pub fn do_sound(&mut self) {
        let voices = &self.voices;
        self.slots.do_sound(|h, id| {
            // Without the voice in the scene, the buffer no longer plays.
            voices
                .iter()
                .find(|v| v.key == Some((h, id)))
                .is_none_or(|v| v.finished)
        });
        for c in self.cars.iter_mut() {
            for n in c.without_request.iter_mut() {
                if *n < 2 {
                    *n += 1;
                } else {
                    *n = STOP_VOICE;
                }
            }
        }
        for v in self.voices.iter_mut() {
            if v.key.is_some() && v.repeat {
                v.without_request = if v.without_request < 2 { v.without_request + 1 } else { STOP_VOICE };
            }
        }
    }

    /// A scene with an engine.
    pub fn with_engine(format: Format, engine: Engine) -> Self {
        let mut scene = Scene::new(format);
        scene.engine = Some(engine);
        scene
    }

    /// Sets the engine rpm, `car+0x2524` ([`Engine::regime`]).
    pub fn set_regime(&mut self, regime: i32) {
        if let Some(m) = self.engine.as_mut() {
            m.regime = regime;
        }
    }

    /// Adds a voice to the scene.
    pub fn join(&mut self, voice: PlayingVoice) {
        self.voices.push(voice);
    }

    /// Removes the voices that ended and those out of range.
    pub fn clear(&mut self) {
        let listener = self.listener;
        self.voices
            .retain(|v| !v.finished && v.inside_range(&listener));
    }

    /// The sound step: mixes the next `frames` and returns the samples (interleaved, `frames ×
    /// channels`). Called by the device callback; the cursors advance between calls.
    pub fn block(&mut self, frames: usize) -> Vec<i16> {
        let rate = self.format.rate;
        let channels = self.format.channels.max(1) as usize;
        if rate == 0 || frames == 0 {
            return Vec::new();
        }

        let mut output: Vec<i16> = Vec::with_capacity(frames * channels);
        let mut done = 0usize;
        while done < frames {
            let this_step = self.frames_until_lap(frames - done, rate);
            let chunk = self.mix(this_step, rate, channels);
            if chunk.is_empty() {
                break;
            }
            output.extend_from_slice(&chunk);
            done += this_step;
        }
        output
    }

    /// How many frames can be mixed at once without passing the end of a repeating voice.
    fn frames_until_lap(&self, maximum: usize, rate: u32) -> usize {
        if rate == 0 {
            return maximum;
        }
        let mut this_step = maximum;
        // The engine.
        if let Some(m) = self.engine.as_ref() {
            if m.ready() && m.repeat {
                this_step = this_step.min(frames_until_end(
                    m.cursor,
                    m.samples.len(),
                    m.touch_rate() as f64 * DELTA_MAXIMUM_ADJUSTMENT / rate as f64,
                ));
            }
        }
        for ci in self.playing_cars() {
            let c = &self.cars[ci];
            for (k, m) in c.voices.iter().enumerate() {
                if c.playing_voice(k) && m.ready() && m.repeat {
                    this_step = this_step.min(frames_until_end(
                        m.cursor,
                        m.samples.len(),
                        m.touch_rate() as f64 * DELTA_MAXIMUM_ADJUSTMENT / rate as f64,
                    ));
                }
            }
        }
        for v in self.voices.iter() {
            if v.ready() && v.repeat && !v.in_heard {
                this_step = this_step.min(frames_until_end(
                    v.cursor,
                    v.samples.len(),
                    v.touch_rate() as f64 * DELTA_MAXIMUM_ADJUSTMENT / rate as f64,
                ));
            }
        }
        // Never 0 (the loop would not advance).
        this_step.max(1)
    }

    /// Indices (in [`Scene::cars`]) of the cars with a voice playing
    /// ([`CarEngine::playing_voice`]). The game requests only the 4 nearest cars (`FUN_0047dc70`);
    /// the others stop by themselves.
    pub fn playing_cars(&self) -> Vec<usize> {
        self.cars
            .iter()
            .enumerate()
            .filter(|(_, c)| c.active && (0..3).any(|k| c.playing_voice(k)))
            .map(|(i, _)| i)
            .collect()
    }

    /// The engine of car `id` (the race identifier, not the index).
    pub fn mut_car(&mut self, id: usize) -> Option<&mut CarEngine> {
        self.cars.iter_mut().find(|c| c.id == id)
    }

    /// Mixes a piece and writes the cursors back.
    fn mix(&mut self, frames: usize, rate: u32, channels: usize) -> Vec<i16> {
        let playing = self.playing_cars();
        // (car, voice) in mixing order, to restore the cursors.
        let mut included: Vec<(usize, usize)> = Vec::new();
        let (output, cursors) = {
            let mut voices: Vec<Voice<'_>> = Vec::with_capacity(1 + self.voices.len());
            if let Some(m) = self.engine.as_ref() {
                if let Some(v) = m.how_voice(
                    self.car_position,
                    &self.listener,
                    self.master_volume,
                    self.environment,
                ) {
                    voices.push(v);
                }
            }
            for &ci in &playing {
                let c = &self.cars[ci];
                for (k, m) in c.voices.iter().enumerate() {
                    if !c.playing_voice(k) {
                        continue;
                    }
                    if let Some(v) =
                        m.how_voice(c.position, &self.listener, self.master_volume, self.environment)
                    {
                        voices.push(v);
                        included.push((ci, k));
                    }
                }
            }
            for v in self.voices.iter() {
                if let Some(x) = v.how_voice(
                    &self.listener,
                    self.master_volume,
                    self.environment,
                    self.gain_in_heard,
                ) {
                    voices.push(x);
                }
            }
            let output = audio_mix::mix_with(&mut voices, rate, channels, frames);
            let cursors: Vec<f64> = voices.iter().map(|v| v.cursor).collect();
            (output, cursors)
        };

        let mut i = 0usize;
        if let Some(m) = self.engine.as_mut() {
            if m.ready() {
                m.cursor = wrap(cursors[i], m.samples.len(), m.repeat);
                m.finished = finished(m.cursor, m.samples.len(), m.repeat);
                m.last_distance =
                    audio_mix::distance(self.car_position, self.listener.position);
                i += 1;
            }
        }
        for &(ci, k) in &included {
            let listener_in = self.listener.position;
            let c = &mut self.cars[ci];
            let distance = audio_mix::distance(c.position, listener_in);
            let m = &mut c.voices[k];
            m.cursor = wrap(cursors[i], m.samples.len(), m.repeat);
            m.finished = finished(m.cursor, m.samples.len(), m.repeat);
            m.last_distance = distance;
            i += 1;
        }
        for v in self.voices.iter_mut() {
            if v.ready() {
                v.cursor = wrap(cursors[i], v.samples.len(), v.repeat);
                v.finished = finished(v.cursor, v.samples.len(), v.repeat);
                if !v.in_heard {
                    v.last_distance = audio_mix::distance(v.position, self.listener.position);
                }
                i += 1;
            }
        }
        output
    }

    /// Plays `blocks` blocks of `frames` samples to the given `output`, for hosts without a
    /// callback. Returns how many samples were accepted.
    pub fn play(&mut self, output: &mut dyn Output, frames: usize, blocks: usize) -> usize {
        let mut total = 0;
        for _ in 0..blocks {
            let block = self.block(frames);
            if block.is_empty() {
                break;
            }
            total += output.write(&block);
        }
        total
    }
}

/// How many frames until the cursor reaches the end of the sample (at least 1).
fn frames_until_end(cursor: f64, len: usize, step_per_frame: f64) -> usize {
    if len == 0 || !(step_per_frame > 0.0) {
        return usize::MAX;
    }
    if !(cursor < len as f64) {
        return 1;
    }
    let remaining = ((len as f64 - cursor) / step_per_frame).ceil();
    if remaining <= 1.0 {
        1
    } else {
        (remaining as usize).min(usize::MAX / 2)
    }
}

/// Wraps the cursor of a repeating sound; leaves the others where they are.
fn wrap(cursor: f64, len: usize, repeat: bool) -> f64 {
    if len == 0 || !repeat {
        return cursor;
    }
    cursor.rem_euclid(len as f64)
}

/// Whether this cursor is past the end of a non-repeating sample.
fn finished(cursor: f64, len: usize, repeat: bool) -> bool {
    !repeat && (len == 0 || cursor >= len as f64)
}

//
// 6. The commentary (`Comment.dat` orders the lines)
//

/// The folder with the lines of language `name`: the installed one (`commentary\<name>`, as the
/// original) if it exists; otherwise the one in `store` if it exists (improvement over the
/// original, which would be silent); otherwise the installed one.
#[must_use]
pub fn line_folder(commentary: &Path, name: &str, store: Option<&Path>) -> PathBuf {
    let installed = commentary.join(name);
    if installed.is_dir() {
        return installed;
    }
    store
        .map(|d| d.join(name))
        .filter(|d| d.is_dir())
        .unwrap_or(installed)
}

/// The commentary: the queue of lines ordered through `Comment.dat`. `lemans.exe` calls
/// `com_Play(n)` of the DLL, which plays line `n` in the configured language; here the queue is by
/// name (for example `"a01.cav"`).
#[derive(Debug, Clone)]
pub struct Commentary {
    index: CommentIndex,
    folder: PathBuf,
    language: usize,
    row: VecDeque<String>,
}

impl Commentary {
    /// Opens the installed commentary: the index (`Data\Commentary\Comment.dat`) and the folder of
    /// language 0 (`English`).
    pub fn open(root: &Path) -> Option<Self> {
        Self::open_in_language(root, 0)
    }

    /// Opens the commentary in `language` (`0..6`): `FUN_10001c30` of `sound.dll` picks the folder
    /// from `+0x14` of the shared structure, the same language as the texts (`lang.dat`).
    pub fn open_in_language(root: &Path, language: usize) -> Option<Self> {
        let store = lm24_core::game_dir::commentary_store();
        Self::open_with_store(root, language, store.as_deref())
    }

    /// [`Commentary::open_in_language`] with the given store (tests use a temporary folder).
    pub fn open_with_store(root: &Path, language: usize, store: Option<&Path>) -> Option<Self> {
        let name = lm24_data::audio_race::LANGUAGE_NAMES.get(language)?;
        let folder = lm24_core::game_dir::data_dir(root).join("Commentary");
        let index = CommentIndex::open(folder.join("Comment.dat")).ok()?;
        Some(Commentary {
            index,
            folder: line_folder(&folder, name, store),
            language,
            row: VecDeque::new(),
        })
    }

    /// The folder with the lines of this language.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The commentary index (`Comment.dat`).
    pub fn index(&self) -> &CommentIndex {
        &self.index
    }

    /// How many lines are waiting.
    pub fn queued(&self) -> usize {
        self.row.len()
    }

    /// Orders a line by name (`com_Play`). Returns `false`, without queueing, if the name is not in
    /// the index of the language.
    pub fn order(&mut self, name: &str) -> bool {
        if self.index.search(self.language, name).is_none() {
            return false;
        }
        self.row.push_back(name.to_string());
        true
    }

    /// Takes the next line and reads it from disk, ready to play. `None` if the queue is empty or
    /// no file can be read (unreadable ones are skipped).
    pub fn next(&mut self) -> Option<PlayingVoice> {
        while let Some(name) = self.row.pop_front() {
            let Ok(data) = std::fs::read(self.folder.join(&name)) else {
                continue;
            };
            let Ok(cav) = cav::Cav::from_bytes(data) else {
                continue;
            };
            return Some(PlayingVoice::from_cav_samples(cav.samples().collect()));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_has_all_six_language_lines() {
        let root = lm24_core::game_dir::root();
        let store = std::env::var_os("LM24_COMMENTARY")
            .map(PathBuf::from)
            .or_else(lm24_core::game_dir::commentary_store)
            .filter(|d| d.is_dir());
        let Some(store) = store.filter(|_| lm24_core::game_dir::exists(&root)) else {
            eprintln!("[skip] no installation or no store");
            return;
        };
        for language in 0..lm24_data::audio_race::LANGUAGES {
            let l = Commentary::open_with_store(&root, language, Some(&store)).expect("Comment.dat");
            let mut lines = 0;
            for b in l.index().blocks() {
                for f in &b.by_language[language] {
                    assert!(l.folder().join(&f.name).is_file(), "{:?} {}", l.folder(), f.name);
                    lines += 1;
                }
            }
            eprintln!("language {language}: {lines} lines in {:?}", l.folder());
            assert!(lines > 0);
        }
    }

    #[test]
    fn lines_comes_from_install_and_after_store() {
        let base = std::env::temp_dir().join(format!("lm24-lines-{}", std::process::id()));
        let (commentary, store) = (base.join("install").join("Commentary"), base.join("commentary"));
        std::fs::create_dir_all(commentary.join("english")).unwrap();
        std::fs::create_dir_all(store.join("french")).unwrap();
        std::fs::create_dir_all(store.join("english")).unwrap();
        let d = Some(store.as_path());
        assert_eq!(line_folder(&commentary, "english", d), commentary.join("english"));
        assert_eq!(line_folder(&commentary, "french", d), store.join("french"));
        assert_eq!(line_folder(&commentary, "german", d), commentary.join("german"));
        assert_eq!(line_folder(&commentary, "french", None), commentary.join("french"));
        let _ = std::fs::remove_dir_all(&base);
    }

    fn ramp(n: usize) -> Vec<i16> {
        (0..n)
            .map(|i| ((i as i32 * 32) % 20_000 - 10_000) as i16)
            .collect()
    }

    fn constant(n: usize, value: i16) -> Vec<i16> {
        vec![value; n]
    }

    #[test]
    fn original_format_and_from_primary_buffer() {
        assert_eq!(
            Format::FROM_ORIGINAL,
            Format {
                rate: 44_100,
                channels: 2
            }
        );
        assert_eq!(Format::CD.samples_per_block(20), 960);
        assert_eq!(Format::FROM_ORIGINAL.samples_per_block(20), 882);
    }

    #[test]
    fn output_wav_saves_one_valid_wav_with_that_received() {
        let mut output = WavOutput::new(Format::new(22_050, 1));
        assert_eq!(output.write(&[10, -10, 20]), 3);
        assert_eq!(output.write(&[-20]), 1);
        assert_eq!(output.samples(), &[10, -10, 20, -20]);
        assert_eq!(output.peak(), 20);
        // rms = sqrt((10² + 10² + 20² + 20²) / 4) = sqrt(250).
        assert!(
            (output.rms() - 250f64.sqrt()).abs() < 1e-9,
            "rms {}",
            output.rms()
        );

        let bytes = output.wav();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(bytes.len(), 44 + 8);
        assert_eq!(
            u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
            22_050
        );
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 1);
        let last = i16::from_le_bytes([bytes[bytes.len() - 2], bytes[bytes.len() - 1]]);
        assert_eq!(last, -20);
    }

    #[test]
    fn play_delivers_blocks_output_and_does_not_run_in_thread() {
        let mut scene = Scene::with_engine(
            Format::new(22_050, 1),
            Engine::new(constant(600, 1_000), 22_050, 4, 8_600),
        );
        scene.set_regime(4_000);
        let mut output = WavOutput::new(Format::new(22_050, 1));
        let total = scene.play(&mut output, 100, 5);
        assert_eq!(total, 500);
        assert_eq!(output.len(), 500);
    }

    // ------------------------------------------------------- o pitch
    #[test]
    fn engine_frequency_is_affine_in_measured_points() {
        assert_eq!(
            affine_engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 750, 8_600),
            28_383
        );
        assert_eq!(
            affine_engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 8_600, 8_600),
            48_097
        );
        assert!((48_097.0f64 / 32_048.0 - 1.5).abs() < 0.01);
        assert!(affine_engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 750, 8_600) > 20_000);

        assert_eq!(ENGINE_MINIMUM_STOP, 2_756);
        assert_eq!(
            affine_engine_frequency(10, 0, 0, 8_600),
            ENGINE_MINIMUM_STOP
        );
        assert_eq!(
            affine_engine_frequency(10, 0, 500, 8_600),
            ENGINE_MINIMUM_STOP
        );
        assert_eq!(
            affine_engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 8_600, 0),
            ENGINE_MINIMUM_STOP
        );

        let mut previous = 0;
        for regime in (0..=8_600).step_by(100) {
            let hz = affine_engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, regime, 8_600);
            assert!(
                hz >= previous,
                "the pitch went down at {regime}: {previous} → {hz}"
            );
            previous = hz;
        }
        assert_eq!(
            affine_engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, -750, 8_600),
            affine_engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 750, 8_600)
        );

        let full = engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 4_300, 8_600, 1.0, 0);
        assert!(engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 4_300, 8_600, 1.5, 0) > full);
        assert_eq!(
            engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 8_600, 8_600, 1.0, 1),
            audio_race::frequency_with_environment(48_097, 1)
        );
        assert!(engine_frequency(VOICE_1_GAIN, VOICE_1_STOP, 8_600, 8_600, 1.0, 1) < 48_097);
        assert_eq!(
            engine_frequency(100_000_000, 0, 8_600, 8_600, 1.0, 0),
            audio_race::MAXIMUM_FREQ
        );
    }

    #[test]
    fn new_engine_uses_table_measured_values() {
        assert_eq!(Engine::gain_per_default(), VOICE_1_GAIN);
        assert_eq!(Engine::stop_per_default(), VOICE_1_STOP);
        let m = Engine::new(ramp(100), 22_050, 4, 8_600);
        assert_eq!(m.gain, VOICE_1_GAIN);
        assert_eq!(m.stop, VOICE_1_STOP);
        assert_eq!(m.maximum, 8_600);
        assert_eq!(m.regime, 0);
        assert_eq!(m.touch_rate(), VOICE_1_STOP as u32);
        assert!(m.repeat);
        assert!(m.use_adjustment);
        assert_eq!(
            m.reference_distance,
            audio_race::DEFAULT_REFERENCE_DISTANCE
        );
        assert_eq!(m.reference_distance, 5_720.0);
        let f = Engine::new(ramp(100), 22_050, 34, 8_600);
        assert_eq!(f.reference_distance, 3_432.0);
        for &i in CANDIDATE_ENGINE {
            let c = Engine::new(ramp(10), 22_050, i, 8_600);
            assert!(c.repeat, "candidate {i} should repeat");
            assert_eq!(c.reference_distance, 5_720.0);
        }
    }

    #[test]
    fn delta_adjustment_approaches_and_moves_away() {
        let mut m = Engine::new(ramp(100), 22_050, 4, 8_600);
        m.use_adjustment = true;
        assert_eq!(m.delta_adjustment(100.0), 1.0);
        m.last_distance = 10_000.0;
        assert!(m.delta_adjustment(9_000.0) > 1.0);
        assert!(m.delta_adjustment(11_000.0) < 1.0);
        assert_eq!(m.delta_adjustment(10_000.0), 1.0);
        assert_eq!(m.delta_adjustment(-20_000.0), 1.0);
        assert!(m.delta_adjustment(-14_000.0) > 1.0);
        m.use_adjustment = false;
        assert_eq!(m.delta_adjustment(9_000.0), 1.0);
    }

    #[test]
    fn slot_table_follows_play_sample() {
        use VoiceRequest::*;
        let mut t = SlotTable {
            limit: Some(2),
            ..Default::default()
        };
        assert_eq!(t.request(1, 0x1f, true), New);
        assert_eq!(t.request(1, 0x1f, true), Same);
        assert_eq!(t.request(1, 0x2e, false), New);
        assert_eq!(t.request(2, 0x1f, true), DoNotPlay, "full and everything playing");
        t.do_sound(|_, _| true);
        assert_eq!(t.request(2, 0x30, false), Reused(1, 0x2e));
        t.do_sound(|_, _| false);
        assert!(t.slots[0].active);
        t.do_sound(|_, _| false);
        assert!(!t.slots[0].active);
        assert_eq!(t.request(7, 0x1f, true), Inherited(1));
        assert_eq!(t.slots.len(), 2);
        t.limit = None;
        for h in 100..400 {
            assert_eq!(t.request(h, 0x2e, false), New);
        }
        t.limit = Some(0);
        t.slots.clear();
        assert_eq!(t.request(0, 0, true), DoNotPlay);
    }

    #[test]
    fn voice_limit_silences_effects_to_more() {
        let mut scene = Scene::new(Format::FROM_ORIGINAL);
        scene.log_effect(0x2e, vec![1000; 100_000], 22_050);
        scene.slots.limit = Some(3);
        let play = |c: &mut Scene, h| c.play_effect(h, 0x2e, 0x4000, 22_050, [0.0; 3], false);
        assert_eq!((0..5).filter(|&h| play(&mut scene, h)).count(), 3);
        assert_eq!(scene.voices.len(), 3);
        scene.slots.limit = None;
        assert_eq!((0..5).filter(|&h| play(&mut scene, h)).count(), 5);
        assert_eq!(scene.voices.len(), 5);
    }

    #[test]
    fn block_exits_in_format_request_and_with_requested_duration() {
        for &(rate, channels) in &[(22_050u32, 1u16), (48_000, 2), (44_100, 2)] {
            let mut scene = Scene::with_engine(
                Format::new(rate, channels),
                Engine::new(ramp(4_000), 22_050, 4, 1_000_000),
            );
            scene.set_regime(500_000);
            let block = scene.block(128);
            assert_eq!(
                block.len(),
                128 * channels as usize,
                "rate {rate}, channels {channels}"
            );
        }
        let mut scene = Scene::new(Format::new(22_050, 1));
        assert!(scene.block(0).is_empty());
        let silence = scene.block(64);
        assert_eq!(silence.len(), 64);
        assert!(silence.iter().all(|s| *s == 0));
        let mut without_rate = Scene::new(Format::new(0, 1));
        assert!(without_rate.block(64).is_empty());
    }

    #[test]
    fn value_constant_engine_exits_with_gain_and_right_attenuation() {
        let expected = |att: f32, master: f32| {
            let g = audio_race::voice_gain(FULL_SAMPLE_VOLUME, att, master, 0);
            audio_mix::to_i16(10_000.0 * g)
        };
        let mut scene = Scene::with_engine(
            Format::new(22_050, 1),
            Engine::new(constant(100_000, 10_000), 22_050, 4, 8_600),
        );

        scene.car_position = [0.0, 0.0, 0.0];
        scene.listener = Listener::at([0.0, 0.0, 0.0]);
        let in_top = scene.block(16);
        assert!(
            in_top.iter().all(|s| *s == expected(1.0, 1.0)),
            "on top: {:?}",
            &in_top[..4]
        );

        scene.engine.as_mut().unwrap().cursor = 0.0;
        scene.car_position = [0.0, 0.0, 11_440.0];
        let middle = scene.block(16);
        assert!(middle.iter().all(|s| *s == expected(0.5, 1.0)), "halfway: {:?}", &middle[..4]);

        scene.engine.as_mut().unwrap().cursor = 0.0;
        scene.car_position = [0.0, 0.0, 22_880.0];
        let quarter = scene.block(16);
        assert!(
            quarter.iter().all(|s| *s == expected(0.25, 1.0)),
            "at four: {:?}",
            &quarter[..4]
        );

        scene.engine.as_mut().unwrap().cursor = 0.0;
        scene.car_position = [0.0, 0.0, 0.0];
        scene.master_volume = 0.5;
        let volume_half = scene.block(16);
        assert!(volume_half.iter().all(|s| *s == expected(1.0, 0.5)));
    }

    #[test]
    fn lap_engine_loop_without_leave_holes() {
        let mut engine = Engine::new(constant(100, 4_000), 22_050, 4, 8_600);
        engine.gain = 0;
        engine.stop = 22_050;
        let mut scene = Scene::with_engine(Format::new(22_050, 1), engine);
        assert!(scene.engine.as_ref().unwrap().repeat);
        let mut output = WavOutput::new(Format::new(22_050, 1));
        scene.play(&mut output, 1_000, 10);
        assert_eq!(output.len(), 10_000);
        let full = audio_race::voice_gain(FULL_SAMPLE_VOLUME, 1.0, 1.0, 0);
        assert!(
            output.samples().iter().all(|s| *s == audio_mix::to_i16(4_000.0 * full)),
            "there was silence in the loop: {} zeros",
            output.samples().iter().filter(|s| **s == 0).count()
        );
        assert!(
            !scene.engine.as_ref().unwrap().finished,
            "the loop cannot end"
        );
        assert_eq!(scene.engine.as_ref().unwrap().cursor, 0.0);
    }

    #[test]
    fn one_voice_that_does_not_repeat_finishes_and_silences_if() {
        let voice = PlayingVoice::in_heard(constant(50, 8_000), 22_050, 0);
        let mut scene = Scene::new(Format::new(22_050, 1));
        scene.join(voice);
        let first = scene.block(50);
        assert!(first.iter().all(|s| *s == 8_000));
        assert!(scene.voices[0].finished);
        let after = scene.block(50);
        assert!(after.iter().all(|s| *s == 0));
        scene.clear();
        assert!(scene.voices.is_empty());
    }

    #[test]
    fn one_line_in_heard_does_not_carry_attenuation_nor_doppler() {
        let voice = PlayingVoice::from_cav(&[0u8; 64]);
        assert!(voice.in_heard);
        assert_eq!(voice.reference_distance, f32::INFINITY);
        assert_eq!(voice.origin_rate, cav::CAV_RATE);
        assert!(!voice.use_adjustment);
        assert_eq!(voice.delta_adjustment(1.0), 1.0);
        assert!(
            voice.inside_range(&Listener::at([1e9, 0.0, 0.0])),
            "the commentary has no range"
        );
        let mut scene = Scene::new(Format::new(22_050, 1));
        scene.listener = Listener::at([100_000.0, 0.0, 0.0]);
        scene.join(PlayingVoice::from_cav_samples(constant(64, 6_000)));
        let block = scene.block(64);
        assert!(
            block.iter().all(|s| *s == 6_000),
            "the commentary faded with distance"
        );
    }

    #[test]
    fn positional_emitter_respects_range_and_table() {
        let emitter = PlayingVoice::positional(
            ramp(10),
            22_050,
            16_000,
            [50_000.0, 0.0, 0.0],
            42,
        );
        assert!(!emitter.in_heard);
        assert!(!emitter.inside_range(&Listener::at([0.0, 0.0, 0.0])));
        assert!(emitter.inside_range(&Listener::at([40_000.0, 0.0, 0.0])));
        assert_eq!(emitter.reference_distance, 14_300.0);
        assert_eq!(emitter.frequency, 16_000);
        assert_eq!(EMITTER_MAXIMUM_DISTANCE, 42_900.0);
    }

    #[test]
    fn commentary_order_per_name_and_does_not_invent_that_does_not_exist() {
        let mut loc = Commentary {
            index: CommentIndex::parse(&[0, 0, 0, 0]).expect("an index of 0 blocks"),
            folder: PathBuf::from("."),
            language: 0,
            row: VecDeque::new(),
        };
        assert_eq!(loc.queued(), 0);
        assert!(loc.next().is_none());
        assert!(!loc.order("a01.cav"));
        assert_eq!(loc.queued(), 0);
    }

    #[test]
    fn sound_units_convert_if_with_one_explicit_scale() {
        assert_eq!(SOUND_UNITS_PER_WORLD_UNIT, 4096.0);
        assert_eq!(
            sound_position([1.0, 2.0, 3.0], SOUND_UNITS_PER_WORLD_UNIT),
            [4096.0, 8192.0, 12288.0]
        );
        assert_eq!(sound_position([1.0, 0.0, 0.0], 64.0), [64.0, 0.0, 0.0]);
        let o = camera_listener([10.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        assert_eq!(o.position, [10.0, 0.0, 0.0]);
        assert_eq!(o.right, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn engine_computes_own_step_until_lap() {
        assert_eq!(frames_until_end(0.0, 100, 1.0), 100);
        assert_eq!(frames_until_end(50.0, 100, 1.0), 50);
        assert_eq!(frames_until_end(0.0, 100, 2.0), 50);
        assert_eq!(frames_until_end(100.0, 100, 1.0), 1);
        assert_eq!(frames_until_end(150.0, 100, 1.0), 1);
        assert_eq!(frames_until_end(0.0, 0, 1.0), usize::MAX);
        assert_eq!(frames_until_end(0.0, 100, 0.0), usize::MAX);
    }


    fn wav(value: i16, n: usize, rate: u32) -> Vec<u8> {
        let data: Vec<u8> = (0..n).flat_map(|_| value.to_le_bytes()).collect();
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes()); // PCM
        b.extend_from_slice(&1u16.to_le_bytes()); // mono
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 2).to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(&data);
        b
    }

    fn bank_and_table() -> (SampleBank, SampleTable) {
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for i in 0..6 {
            offsets.push(data.len() as u32);
            data.extend(wav((i as i16 + 1) * 1000, 2_000, 22_050));
        }
        let bank = SampleBank::parse(data).expect("bank");
        let binding = [0usize, 1, 2, 5, 4, 3];
        let records = (0..6)
            .map(|id| engine_audio::SampleRecord {
                offset: offsets[binding[id]],
                gain: 0x4000,
                slope: 10_000 + id as i32 * 1_000,
                base: 3_000 + id as i32 * 100,
                size: 0,
            })
            .collect();
        (bank, SampleTable { records })
    }

    fn lim() -> RegimeThresholds {
        RegimeThresholds {
            l_a: 6000,
            l_b: 5000,
            l_c: 3000,
            l_d: 2000,
        }
    }

    #[test]
    fn two_cars_with_different_sets_open_different_samples() {
        let (bank, table) = bank_and_table();
        let a = CarEngine::from_bank(&bank, &table, 0, 0, lim(), 7000).expect("set 0");
        let b = CarEngine::from_bank(&bank, &table, 1, 1, lim(), 7000).expect("set 1");
        let value = |m: &CarEngine, k: usize| m.voices[k].samples[0];
        assert_eq!(
            [value(&a, 0), value(&a, 1), value(&a, 2)],
            [1000, 2000, 3000]
        );
        assert_eq!(
            [value(&b, 0), value(&b, 1), value(&b, 2)],
            [6000, 5000, 4000]
        );
        assert_ne!(a.voices[0].samples, b.voices[0].samples);
        assert_eq!(b.voices.map(|v| v.index), [3, 4, 5], "the table id");
        assert!(CarEngine::from_bank(&bank, &table, 2, 2, lim(), 7000).is_none());
    }

    #[test]
    fn tone_falls_in_gear_swap() {
        let (bank, table) = bank_and_table();
        let mut m = CarEngine::from_bank(&bank, &table, 0, 0, lim(), 7000).unwrap();
        let sequence = [
            (3000, 0x1000),
            (5000, 0x1000),
            (6800, 0x1000),
            (4200, 0),
            (4800, 0x1000),
            (6400, 0x1000),
        ];
        let mut f1 = Vec::new();
        for (rpm, acc) in sequence {
            m.set(rpm, acc, [0.0; 3]);
            f1.push(m.frequencies()[1]);
        }
        assert!(f1[0] < f1[1] && f1[1] < f1[2], "rises with the rpm: {f1:?}");
        assert!(f1[3] < f1[2], "drops on the gear change: {f1:?}");
        assert!(f1[4] > f1[3] && f1[5] > f1[4], "rises again: {f1:?}");
        m.set(6800, 0x1000, [0.0; 3]);
        assert_eq!(m.mix.volumes[0..2], [0, 0]);
        assert_eq!(m.mix.volumes[2], 0x4000);
        m.set(4200, 0, [0.0; 3]);
        assert_eq!(m.mix.volumes[2], 0);
        assert_eq!(m.mix.volumes[1], 0x4000);
    }

    fn rms_of(scene: &mut Scene, frames: usize) -> f64 {
        let b = scene.block(frames);
        let sum: f64 = b.iter().map(|&s| (s as f64) * (s as f64)).sum();
        (sum / b.len().max(1) as f64).sqrt()
    }

    #[test]
    fn car_attenuation_and_root_1_over_d() {
        let (bank, table) = bank_and_table();
        let ref_ = audio_race::DEFAULT_REFERENCE_DISTANCE;
        let measure = |d: f32| {
            let mut scene = Scene::new(Format::FROM_ORIGINAL);
            let mut m = CarEngine::from_bank(&bank, &table, 0, 0, lim(), 7000).unwrap();
            m.set(1000, 0, [0.0, 0.0, d]);
            scene.cars.push(m);
            rms_of(&mut scene, 2_000)
        };
        let near = measure(ref_ * 0.5);
        let far = measure(ref_ * 2.0);
        assert!(near > 0.0);
        let ratio = far / near;
        assert!((ratio - 0.5_f64.sqrt()).abs() < 0.08, "ratio {ratio}");
    }

    #[test]
    fn engine_that_leaves_of_be_request_silences_if() {
        let (bank, table) = bank_and_table();
        let mut scene = Scene::new(Format::FROM_ORIGINAL);
        let mut never = CarEngine::from_bank(&bank, &table, 1, 0, lim(), 7000).unwrap();
        never.position = [0.0, 0.0, 1_000.0];
        scene.cars.push(never);
        let mut m = CarEngine::from_bank(&bank, &table, 0, 0, lim(), 7000).unwrap();
        m.set(1000, 0, [0.0, 0.0, 1_000.0]);
        assert_eq!(m.without_request, [0, STOP_VOICE, STOP_VOICE]);
        scene.cars.push(m);
        assert_eq!(scene.playing_cars(), vec![1], "never played without a request");
        scene.block(500);
        assert!(scene.cars[1].voices[0].cursor > 0.0);
        assert_eq!(scene.cars[0].voices[0].cursor, 0.0);
        scene.do_sound();
        scene.do_sound();
        assert!(scene.cars[1].playing_voice(0), "2 DoSound without a request: still playing");
        scene.do_sound();
        assert!(!scene.cars[1].playing_voice(0), "third one: stops");
        assert!(scene.playing_cars().is_empty());
        let spot = scene.cars[1].voices[0].cursor;
        scene.block(500);
        assert_eq!(scene.cars[1].voices[0].cursor, spot, "does not advance when stopped");
        scene.cars[1].set(1000, 0, [0.0, 0.0, 1_000.0]);
        assert_eq!(scene.cars[1].voices[0].cursor, spot, "resumes where it stopped");
        scene.block(500);
        assert!(scene.cars[1].voices[0].cursor != spot);
        scene.cars[1].live = false;
        scene.cars[1].set(1000, 0, [0.0, 0.0, 1_000.0]);
        assert_eq!(scene.cars[1].without_request[0], 0, "the earlier request");
        assert!(scene.cars[1].voices[0].sample_volume > 0);
    }

    #[test]
    fn request_p2_arrives_to_requested_voice_tone() {
        let (bank, table) = bank_and_table();
        let mut m = CarEngine::from_bank(&bank, &table, 0, 0, lim(), 7000).unwrap();
        assert!(m.voices[0].use_adjustment);
        m.p2 = -500;
        m.set(1000, 0, [0.0; 3]);
        let a = m.voices[0].request_adjustment.unwrap();
        assert!((a - (1.0 + 10.0 * 500.0 / 48_618.6)).abs() < 1e-4, "{a}");
        assert_eq!(m.voices[1].request_adjustment, None, "voice 1 was not requested");
        let base = m.voices[0].frequency(1.0, 0) as f32;
        assert_eq!(m.voices[0].frequency(a, 0), (base * a) as u32);
        m.p2 = 0;
        m.set(1000, 0, [0.0; 3]);
        assert_eq!(m.voices[0].request_adjustment, Some(1.0), "p2 = 0: no adjustment");
    }


    fn scene_with_effect(id: u32) -> Scene {
        let mut scene = Scene::new(Format::FROM_ORIGINAL);
        scene.log_effect(id, constant(30_000, 8_000), 22_050);
        scene
    }

    #[test]
    fn play_effect_uses_logged_sample_and_attenuation_1_over_d() {
        let mut empty = Scene::new(Format::FROM_ORIGINAL);
        assert!(!empty.play_effect(1, 0x2e, 0x4000, 22_050, [0.0; 3], false));
        assert!(empty.voices.is_empty());

        let ref_ = audio_race::sample(0x2e)
            .unwrap()
            .reference_distance;
        let measure = |d: f32| {
            let mut scene = scene_with_effect(0x2e);
            assert!(scene.play_effect(1, 0x2e, 0x4000, 22_050, [0.0, 0.0, d], false));
            assert_eq!(scene.voices[0].key, Some((1, 0x2e)));
            assert_eq!(scene.voices[0].sample_volume, 0x4000);
            assert_eq!(scene.voices[0].frequency, 22_050);
            rms_of(&mut scene, 1_000)
        };
        let near = measure(ref_ * 0.5);
        let far = measure(ref_ * 2.0);
        assert!(near > 0.0);
        assert!(((far / near) - 0.707).abs() < 0.08, "{}", far / near);
    }

    #[test]
    fn play_effect_reuses_same_handle_e_buffer_id() {
        let mut scene = scene_with_effect(0x30);
        scene.play_effect(1, 0x30, 0x4000, 22_050, [0.0; 3], false);
        scene.block(500);
        let moved = scene.voices[0].cursor;
        assert!(moved > 0.0);
        scene.play_effect(1, 0x30, 0x2000, 22_050, [0.0; 3], false);
        assert_eq!(scene.voices.len(), 1);
        assert_eq!(scene.voices[0].sample_volume, 0x2000);
        assert_eq!(scene.voices[0].cursor, moved, "goes on without restarting");
        scene.play_effect(1, 0x30, 0x2000, 22_050, [0.0; 3], true);
        assert_eq!(scene.voices[0].cursor, moved, "with repeat, `Play` does not rewind");
        let mut c2 = scene_with_effect(0x2f);
        c2.play_effect(1, 0x2f, 0x4000, 22_050, [0.0; 3], true);
        c2.block(500);
        assert!(c2.voices[0].cursor > 0.0);
        c2.play_effect(1, 0x2f, 0x4000, 22_050, [0.0; 3], true);
        assert_eq!(c2.voices[0].cursor, 0.0, "restarts");
        scene.play_effect(3, 0x30, 0x2000, 22_050, [0.0; 3], false);
        assert_eq!(scene.voices.len(), 2, "another handle, another voice");
    }

    #[test]
    fn from_sound_silences_loop_that_left_of_be_request() {
        let mut scene = scene_with_effect(0x1f);
        assert!(audio_race::sample(0x1f).unwrap().repeat);
        scene.play_effect(0, 0x1f, 0x4000, 22_050, [0.0; 3], false);
        scene.block(300);
        scene.do_sound();
        scene.do_sound(); // 1 -> 2
        assert_eq!(scene.voices.len(), 1);
        scene.play_effect(0, 0x1f, 0x4000, 22_050, [0.0; 3], false);
        scene.do_sound();
        scene.do_sound();
        assert_eq!(scene.voices.len(), 1, "the request reset the counter");
        scene.do_sound();
        assert!(scene.voices[0].stop(), "third DoSound without a request: stops");
        let spot = scene.voices[0].cursor;
        scene.block(500);
        assert_eq!(scene.voices[0].cursor, spot, "does not advance when stopped");
        scene.play_effect(0, 0x1f, 0x4000, 22_050, [0.0; 3], false);
        assert!(!scene.voices[0].stop());
        assert_eq!(scene.voices[0].cursor, spot, "`Play` with repeat resumes where it stopped");
        assert_eq!(scene.voices.len(), 1);

        let mut scene = scene_with_effect(0x2f);
        assert!(!audio_race::sample(0x2f).unwrap().repeat);
        scene.play_effect(0, 0x2f, 0x4000, 22_050, [0.0; 3], true);
        for _ in 0..5 {
            scene.do_sound();
        }
        assert_eq!(scene.voices.len(), 1, "without repeat it waits for the end of the buffer");
    }
}
