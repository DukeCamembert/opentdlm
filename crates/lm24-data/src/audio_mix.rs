//! The audio mixer: the maths that joins several voices into one output signal (resampling,
//! attenuation, pan, sum and saturation).
//!
//! The voices are 16-bit PCM samples, from the `.cav` files ([`crate::cav`]) or from `LeMans.sam`
//! ([`crate::sam`]). It opens no device.

/// A point in space. With the default reference, the units are those of the game engine (see
/// [`DEFAULT_REFERENCE_DISTANCE`]).
pub type Vec3 = [f32; 3];

/// Reference distance used by the attenuation when the voice gives no other: the default of the
/// sample table of `sound.dll`.
pub const DEFAULT_REFERENCE_DISTANCE: f32 = 5720.0;

/// Where the listener is and which way its "right" points; decides the attenuation and the pan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Listener {
    /// Position of the listener.
    pub position: Vec3,
    /// Direction of the listener's right (the right channel).
    pub right: Vec3,
    /// Where the listener looks.
    pub front: Vec3,
}

impl Default for Listener {
    /// The listener at the origin, looking forward, with the right at `+X`.
    fn default() -> Self {
        Listener {
            position: [0.0, 0.0, 0.0],
            right: [1.0, 0.0, 0.0],
            front: [0.0, 0.0, -1.0],
        }
    }
}

impl Listener {
    /// A listener at this position, with the default right (`+X`).
    pub fn at(position: Vec3) -> Self {
        Listener {
            position,
            ..Default::default()
        }
    }

    /// The same listener, with another right.
    pub fn with_right(mut self, right: Vec3) -> Self {
        self.right = right;
        self
    }

    /// The same listener, looking elsewhere.
    pub fn with_front(mut self, front: Vec3) -> Self {
        self.front = front;
        self
    }
}

/// Distance between two points.
pub fn distance(a: Vec3, b: Vec3) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Attenuation by distance, in `0..=1`: 1 up to the reference distance and then `reference /
/// distance` (`sound.dll` `0x10003360`).
pub fn distance_attenuation(dist: f32, reference: f32) -> f32 {
    if reference.is_nan() || dist.is_nan() {
        return 1.0;
    }
    // A negative reference does not exist in the game's table; treated as 0.
    let r = if reference > 0.0 { reference } else { 0.0 };
    if !(dist > r) {
        return 1.0;
    }
    // Here `dist > r >= 0`, so the division is safe.
    r / dist
}

/// Below this distance to the listener the sound is centred (`0x1000c144`, `0x100033a3`).
pub const DISTANCE_WITHOUT_PANORAMIC: f32 = 572.0;

/// The `SetPan` value (`FUN_100033a0`), in hundredths of a decibel (`+` = to the right): the
/// projection of the *listener → voice* vector on the right.
pub fn pan_in_hundredths(position: Vec3, listener: &Listener) -> i32 {
    let d: Vec3 = std::array::from_fn(|k| position[k] - listener.position[k]);
    if distance(position, listener.position) < DISTANCE_WITHOUT_PANORAMIC {
        return 0;
    }
    let scale = |v: Vec3| d[0] * v[0] + d[1] * v[1] + d[2] * v[2];
    let (l, f) = (scale(listener.right), scale(listener.front));
    let h = (l * l + f * f).sqrt();
    if !(h > 0.0) {
        return 0;
    }
    let mut a = (f / h).clamp(-1.0, 1.0).acos();
    if a > std::f32::consts::FRAC_PI_2 {
        a = std::f32::consts::PI - a;
    }
    let value = (a * std::f32::consts::FRAC_2_PI * 10_000.0) as i32;
    // The sign is that of the `ftol` of the projection (`0x10003451`, `0x100034b3`).
    if l as i32 >= 0 {
        value
    } else {
        -value
    }
}

/// Pan: returns `(left_gain, right_gain)` for a voice, with the DirectSound `SetPan` law: only the
/// opposite side gets quieter.
pub fn pan(position: Vec3, listener: &Listener) -> (f32, f32) {
    let p = pan_in_hundredths(position, listener);
    let other = crate::audio_race::decibel_factor(-p.abs());
    if p >= 0 {
        (other, 1.0)
    } else {
        (1.0, other)
    }
}

/// A sample resampled by linear interpolation. `cursor` is the reading point in source samples,
/// possibly fractional.
pub fn resample_linear(samples: &[i16], cursor: f64) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    if !(cursor > 0.0) {
        return samples[0] as f32;
    }
    let i = cursor.floor() as usize;
    if i + 1 >= samples.len() {
        return samples[samples.len() - 1] as f32;
    }
    let frac = (cursor - i as f64) as f32;
    let a = samples[i] as f32;
    let b = samples[i + 1] as f32;
    a + (b - a) * frac
}

/// Saturation to `i16`: clamps instead of wrapping. `NaN` becomes 0.
pub fn to_i16(x: f32) -> i16 {
    if x.is_nan() {
        return 0;
    }
    if x >= i16::MAX as f32 {
        i16::MAX
    } else if x <= i16::MIN as f32 {
        i16::MIN
    } else {
        x.round() as i16
    }
}

/// Converts signed 16-bit little-endian mono PCM into samples.
pub fn pcm16_le_samples(bytes: &[u8]) -> Vec<i16> {
    bytes
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect()
}

/// A voice of the mix: samples, rate and state of a playing sound.
#[derive(Debug, Clone)]
pub struct Voice<'a> {
    /// The source samples (16-bit PCM).
    pub samples: &'a [i16],
    /// Rate of the source samples (Hz). If 0, the voice is ignored.
    pub sample_rate: u32,
    /// Volume of this voice (1.0 = as in the file).
    pub gain: f32,
    /// Reading point, in source samples (may be fractional).
    pub cursor: f64,
    /// The output sample at which this voice starts.
    pub start_frame: usize,
    /// Where the voice is in space.
    pub position: Vec3,
    /// Who is listening.
    pub listener: Listener,
    /// Reference distance of the attenuation (`+0x18` of the sample in the DLL table).
    pub reference_distance: f32,
}

impl<'a> Voice<'a> {
    /// A voice at the listener's ear (no attenuation, centred), starting now.
    pub fn new(samples: &'a [i16], sample_rate: u32, gain: f32) -> Self {
        Voice {
            samples,
            sample_rate,
            gain,
            cursor: 0.0,
            start_frame: 0,
            position: [0.0, 0.0, 0.0],
            listener: Listener::default(),
            reference_distance: DEFAULT_REFERENCE_DISTANCE,
        }
    }

    /// The same voice, placed in space.
    pub fn at(mut self, position: Vec3, listener: Listener) -> Self {
        self.position = position;
        self.listener = listener;
        self
    }

    /// The same voice, starting at output sample `frame`.
    pub fn starting_at(mut self, frame: usize) -> Self {
        self.start_frame = frame;
        self
    }

    /// The same voice, with another reference distance.
    pub fn with_reference_distance(mut self, d0: f32) -> Self {
        self.reference_distance = d0;
        self
    }

    /// Whether everything was read.
    pub fn finished(&self) -> bool {
        self.cursor >= self.samples.len() as f64
    }
}

/// The gains per channel of this voice (mono = only the attenuation; stereo = with the pan).
fn channel_gains(voice: &Voice<'_>, channels: usize) -> Vec<f32> {
    let att = distance_attenuation(
        distance(voice.position, voice.listener.position),
        voice.reference_distance,
    );
    match channels {
        // A single channel has no left or right: the voice is worth its attenuation.
        1 => vec![att],
        // Stereo: the `SetPan` pan.
        2 => {
            let (l, r) = pan(voice.position, &voice.listener);
            vec![att * l, att * r]
        }
        // More than two channels: no pan; the energy is shared.
        n => vec![att / (n as f32).sqrt(); n],
    }
}

/// Mixes the voices into a buffer of `frames` samples per channel. Returns `frames × channels`
/// interleaved elements and advances the cursors.
pub fn mix_with(
    voices: &mut [Voice<'_>],
    out_rate: u32,
    channels: usize,
    frames: usize,
) -> Vec<i16> {
    if out_rate == 0 || channels == 0 || frames == 0 {
        return Vec::new();
    }
    // Accumulates in floating point: adding everything and saturating only at the end loses less.
    let mut acc = vec![0.0f32; frames * channels];

    for voice in voices.iter_mut() {
        if voice.samples.is_empty() || voice.sample_rate == 0 {
            continue;
        }
        let gains = channel_gains(voice, channels);
        let step = voice.sample_rate as f64 / out_rate as f64;
        let last = voice.samples.len() as f64;

        for frame in 0..frames {
            if frame < voice.start_frame {
                continue;
            }
            if voice.cursor >= last {
                break;
            }
            let s = resample_linear(voice.samples, voice.cursor) * voice.gain;
            let base = frame * channels;
            for (ch, g) in gains.iter().enumerate() {
                acc[base + ch] += s * g;
            }
            voice.cursor += step;
        }
    }

    acc.into_iter().map(to_i16).collect()
}

/// Mixes the voices in mono: `frames` samples, without pan (see [`mix_with`]).
pub fn mix(voices: &mut [Voice<'_>], out_rate: u32, frames: usize) -> Vec<i16> {
    mix_with(voices, out_rate, 1, frames)
}

/// Writes the RIFF WAVE header (16-bit PCM) and the samples. `channels` should be 1 or 2.
pub fn wav_bytes(samples: &[i16], sample_rate: u32, channels: u16) -> Vec<u8> {
    let channels = channels.max(1);
    let data_len = samples.len() * 2;
    let block_align = channels * 2;
    let byte_rate = sample_rate * block_align as u32;

    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    // fmt: PCM, 16 bits, no extra fields
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // 1 = PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
                                                 // data
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}
