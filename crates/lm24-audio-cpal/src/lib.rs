//! Device audio output (`cpal`) for the *Le Mans 24 Hours* rewrite.
//!
//! # Where this lives, and why
//!
//! The engine (`lm24-engine`) decides what to play and produces blocks of samples. It is pure Rust
//! with no device, so all of it can be tested without a sound card. Talking to the card is
//! presentation and lives outside the engine, just as `lm24-render-bevy` talks to the GPU while the
//! engine only describes the scene.
//!
//! ```text
//! lm24-engine::audio    scene -> sample blocks (pure Rust, testable)
//!        ^  trait `Output`
//!        |        |-- lm24_engine::audio::WavOutput    (writes a file: tests, diagnostics)
//!        '--------+-- lm24_audio_cpal::CpalOutput       (this crate: talks to the card)
//!                        ^
//!                        '-- `lm24-app` (the game) connects both ends
//! ```
//!
//! **Why a separate crate:** a hardware dependency inside the engine would drag `cpal` (and ALSA on
//! Linux) into every engine test run.
//!
//! **Why `cpal` and not DirectSound:** the original uses DirectSound (`sound.dll`), which is
//! obsolete and Windows-only. `cpal` is the portable layer (WASAPI on Windows) and Bevy already
//! brings it in through `rodio`.
//!
//! # What `cpal` imposes
//!
//! `cpal` pulls samples: the device calls our callback on its own thread and we must fill the
//! buffer right away. The engine produces whenever the presenter asks. A queue bridges the two:
//! [`CpalOutput::write`] (the engine's [`Output`]) pushes samples and the callback pops them. That
//! is the only thread on this path, and it belongs to `cpal`.
//!
//! Queue rules, so that latency stays bounded and the sound does not stutter:
//! - the queue has a limit (1 s of sound by default); when full, the oldest sample is dropped and
//!   counted ([`Statistics::discarded`]);
//! - when the callback asks for more than there is, the rest is filled with silence and counted as
//!   a gap ([`Statistics::gaps`]).
//!
//! The tests cover the queue and the sample conversion, which need no device. The one test that
//! opens a device is marked `#[ignore]`.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};

use lm24_engine::audio::{Format, Output};

/// How much sound may wait in the queue by default, in seconds.
///
/// One second is far more than the ~20 ms the card asks for at a time; it only lets the producer
/// run ahead of a slow frame without a dropout.
pub const SECONDS_IN_ROW: u32 = 1;

/// Errors when opening the output, each with the underlying `cpal` cause.
#[derive(Debug)]
pub enum OutputError {
    /// The machine has no output device.
    WithoutDevice,
    /// The device did not report its default format.
    WithoutFormat(cpal::DefaultStreamConfigError),
    /// The device did not report the formats it supports.
    Configs(cpal::SupportedStreamConfigsError),
    /// The device does not support the requested format.
    FormatNotSupported {
        /// What was requested.
        request: Format,
        /// The device's default format (what would be used without a request).
        by_default: Format,
    },
    /// The device's sample format is not one we can convert to.
    SampleFormatNotSupported(SampleFormat),
    /// `cpal` refused to build the stream.
    Build(cpal::BuildStreamError),
    /// The stream was built but did not start.
    Play(cpal::PlayStreamError),
    /// There is no output with this name (the one chosen on screen 2 no longer exists).
    NotFound(String),
}

impl fmt::Display for OutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OutputError::WithoutDevice => write!(f, "there is no sound output device"),
            OutputError::WithoutFormat(e) => write!(f, "the device did not report its format: {e}"),
            OutputError::Configs(e) => write!(f, "the device did not report its configurations: {e}"),
            OutputError::FormatNotSupported { request, by_default } => write!(
                f,
                "the device does not support {} Hz / {} channels (default: {} Hz / {} channels)",
                request.rate, request.channels, by_default.rate, by_default.channels
            ),
            OutputError::SampleFormatNotSupported(f_) => {
                write!(f, "cannot convert to sample format {f_:?}")
            }
            OutputError::Build(e) => write!(f, "cpal refused to build the stream: {e}"),
            OutputError::Play(e) => write!(f, "the stream did not start: {e}"),
            OutputError::NotFound(name) => write!(f, "there is no sound output named '{name}'"),
        }
    }
}

impl std::error::Error for OutputError {}

/// Output counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Statistics {
    /// Samples delivered by the engine.
    pub received: u64,
    /// Samples lost because the queue was full (the oldest goes first).
    pub discarded: u64,
    /// Times the callback asked for samples and there were none.
    pub gaps: u64,
    /// Silent samples inserted because the queue was empty (the sum of all gaps).
    pub samples_in_lack: u64,
}

/// The queue between the engine and the device callback.
///
/// Private to [`CpalOutput`], and separate from it so it can be tested without a device.
#[derive(Debug)]
struct Row {
    samples: VecDeque<i16>,
    limit: usize,
    statistics: Statistics,
}

impl Row {
    fn new(limit: usize) -> Self {
        Row {
            samples: VecDeque::new(),
            limit: limit.max(1),
            statistics: Statistics::default(),
        }
    }

    /// Takes a block from the engine. When the queue is full, drops the oldest sample (latency
    /// stays within the limit).
    fn push(&mut self, samples: &[i16]) -> usize {
        for s in samples {
            while self.samples.len() >= self.limit {
                self.samples.pop_front();
                self.statistics.discarded += 1;
            }
            self.samples.push_back(*s);
        }
        self.statistics.received += samples.len() as u64;
        samples.len()
    }

    /// Fills what the device asked for; whatever is missing is silence.
    fn fill<T: Sample + FromSample<i16>>(&mut self, output: &mut [T]) {
        let mut missing = 0u64;
        for destination in output.iter_mut() {
            match self.samples.pop_front() {
                Some(s) => *destination = T::from_sample(s),
                None => {
                    *destination = T::from_sample(0i16);
                    missing += 1;
                }
            }
        }
        if missing > 0 {
            self.statistics.gaps += 1;
            self.statistics.samples_in_lack += missing;
        }
    }

    /// How much sound is waiting now.
    fn pending(&self) -> usize {
        self.samples.len()
    }
}

/// Device output. Keeps the `cpal` stream alive: dropping it stops the sound.
///
/// Create it with [`CpalOutput::open`] (the device's default format) or [`CpalOutput::open_with`]
/// (the format the engine wants). After that it is an [`Output`] like any other.
pub struct CpalOutput {
    format: Format,
    name: String,
    row: Arc<Mutex<Row>>,
    _stream: cpal::Stream,
}

impl CpalOutput {
    /// Opens the default output device in its default format.
    pub fn open() -> Result<Self, OutputError> {
        let (device, config) = device_and_config(None, None)?;
        Self::build(device, config)
    }

    /// Opens the output with this name (one of [`outputs`]; `None` = the default), requesting a
    /// format. If no output has that name: [`OutputError::NotFound`].
    pub fn open_node(name: Option<&str>, format: Format) -> Result<Self, OutputError> {
        let (device, config) = device_and_config(name, Some(format))?;
        Self::build(device, config)
    }

    /// Opens the default output device, requesting a specific format.
    ///
    /// If the device cannot do it, returns [`OutputError::FormatNotSupported`] carrying the default
    /// format, so the caller can try again with that.
    pub fn open_with(format: Format) -> Result<Self, OutputError> {
        let (device, config) = device_and_config(None, Some(format))?;
        Self::build(device, config)
    }

    fn build(device: cpal::Device, config: cpal::SupportedStreamConfig) -> Result<Self, OutputError> {
        let format = Format::new(config.sample_rate(), config.channels());
        // In `cpal` 0.17 `SampleRate`/`ChannelCount` are aliases (`u32`/`u16`), not new types, and
        // `name()` is deprecated in favour of `description`.
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| "<unnamed>".to_string());
        let limit = (format.rate as usize).max(1) * (format.channels as usize).max(1) * SECONDS_IN_ROW as usize;
        let row = Arc::new(Mutex::new(Row::new(limit)));

        let stream_config: cpal::StreamConfig = config.config();
        let sample_format = config.sample_format();
        let stream = match sample_format {
            SampleFormat::I8 => build_stream::<i8>(&device, &stream_config, &row),
            SampleFormat::I16 => build_stream::<i16>(&device, &stream_config, &row),
            SampleFormat::I32 => build_stream::<i32>(&device, &stream_config, &row),
            SampleFormat::I64 => build_stream::<i64>(&device, &stream_config, &row),
            SampleFormat::U8 => build_stream::<u8>(&device, &stream_config, &row),
            SampleFormat::U16 => build_stream::<u16>(&device, &stream_config, &row),
            SampleFormat::U32 => build_stream::<u32>(&device, &stream_config, &row),
            SampleFormat::U64 => build_stream::<u64>(&device, &stream_config, &row),
            SampleFormat::F32 => build_stream::<f32>(&device, &stream_config, &row),
            SampleFormat::F64 => build_stream::<f64>(&device, &stream_config, &row),
            other => return Err(OutputError::SampleFormatNotSupported(other)),
        }?;
        stream.play().map_err(OutputError::Play)?;

        Ok(CpalOutput { format, name, row, _stream: stream })
    }

    /// Pauses the stream without losing the queued sound (music pause, an improvement).
    pub fn pause(&self) {
        let _ = self._stream.pause();
    }

    /// Resumes a stream paused by [`CpalOutput::pause`] from where it was.
    pub fn continue_(&self) {
        let _ = self._stream.play();
    }

    /// Name of the device that was opened.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Queue counters (received, discarded and gaps).
    pub fn statistics(&self) -> Statistics {
        self.row.lock().map(|f| f.statistics).unwrap_or_default()
    }

    /// How much sound is waiting to be played, in samples.
    pub fn pending(&self) -> usize {
        self.row.lock().map(|f| f.pending()).unwrap_or(0)
    }

    /// How much sound is waiting, in seconds (the current latency).
    pub fn latency_in_seconds(&self) -> f64 {
        let by_frame = self.format.channels.max(1) as f64;
        self.pending() as f64 / by_frame / self.format.rate.max(1) as f64
    }
}

impl Output for CpalOutput {
    fn format(&self) -> Format {
        self.format
    }

    fn write(&mut self, samples: &[i16]) -> usize {
        match self.row.lock() {
            Ok(mut f) => f.push(samples),
            Err(e) => e.into_inner().push(samples),
        }
    }
}

/// Builds the output stream for a concrete sample type.
fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    row: &Arc<Mutex<Row>>,
) -> Result<cpal::Stream, OutputError>
where
    T: SizedSample + FromSample<i16>,
{
    let callback_row = Arc::clone(row);
    let stream = device
        .build_output_stream(
            config,
            move |output: &mut [T], _info: &cpal::OutputCallbackInfo| {
                // The callback must never panic: a poisoned mutex is used anyway.
                let mut f = match callback_row.lock() {
                    Ok(f) => f,
                    Err(e) => e.into_inner(),
                };
                f.fill(output);
            },
            move |error: cpal::StreamError| {
                eprintln!("[lm24-audio] sound device error: {error}");
            },
            None,
        )
        .map_err(OutputError::Build)?;
    Ok(stream)
}

/// The name of a device (the `description` of `cpal` 0.17).
fn name_of(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| "<unnamed>".to_string())
}

/// Picks the device and its configuration.
///
/// `name = None` is the default device; otherwise the first with that name. `request = None` keeps
/// the device's default format; `Some(format)` looks for a supported configuration with that rate
/// and channel count.
fn device_and_config(
    name: Option<&str>,
    request: Option<Format>,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig), OutputError> {
    let host = cpal::default_host();
    let device = match name {
        None => host.default_output_device().ok_or(OutputError::WithoutDevice)?,
        Some(n) => host
            .output_devices()
            .ok()
            .and_then(|mut l| l.find(|d| name_of(d) == n))
            .ok_or_else(|| OutputError::NotFound(n.to_string()))?,
    };
    let by_default = device.default_output_config().map_err(OutputError::WithoutFormat)?;

    let Some(request) = request else {
        return Ok((device, by_default));
    };
    if by_default.sample_rate() == request.rate && by_default.channels() == request.channels {
        return Ok((device, by_default));
    }

    let mut strips = device.supported_output_configs().map_err(OutputError::Configs)?;
    let found = strips.find(|c| {
        c.channels() == request.channels
            && c.min_sample_rate() <= request.rate
            && request.rate <= c.max_sample_rate()
    });
    let Some(strip) = found else {
        return Err(OutputError::FormatNotSupported {
            request,
            by_default: Format::new(by_default.sample_rate(), by_default.channels()),
        });
    };
    Ok((device, strip.with_sample_rate(request.rate)))
}

/// One sound output of the machine, as listed on line 0 of screen 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputInfo {
    /// The name (the one [`CpalOutput::open_node`] looks for).
    pub name: String,
    /// Channels of the default format (0 if the device does not report it).
    pub channels: u16,
    /// Is it the system's default output?
    pub by_default: bool,
}

/// The sound outputs in `cpal` order, with their channel count and which one is the default. Empty
/// without a host or without outputs.
pub fn outputs() -> Vec<OutputInfo> {
    let host = cpal::default_host();
    let standard = host.default_output_device().map(|d| name_of(&d));
    match host.output_devices() {
        Ok(list) => list
            .map(|d| {
                let name = name_of(&d);
                OutputInfo {
                    channels: d.default_output_config().map(|c| c.channels()).unwrap_or(0),
                    by_default: standard.as_deref() == Some(name.as_str()),
                    name,
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Converts a 16-bit sample to the device's type.
///
/// This is just `cpal`'s `FromSample`, wrapped so the conversion can be tested (`i16::MAX` must
/// give the target's maximum and silence its midpoint).
pub fn convert<T: Sample + FromSample<i16>>(value: i16) -> T {
    T::from_sample(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shortcut: a small queue for the tests.
    fn row(limit: usize) -> Row {
        Row::new(limit)
    }

    #[test]
    fn row_returns_that_received_by_right_order() {
        let mut f = row(100);
        assert_eq!(f.push(&[1, 2, 3]), 3);
        assert_eq!(f.push(&[4, 5]), 2);
        assert_eq!(f.pending(), 5);

        // The device asks for 3 `f32` samples: the first 3 come out.
        let mut request = [0.0f32; 3];
        f.fill(&mut request);
        // 1/32768, 2/32768, 3/32768 (cpal's `f32` spans -1.0 to 1.0).
        assert!((request[0] - convert::<f32>(1)).abs() < 1e-12);
        assert!((request[1] - convert::<f32>(2)).abs() < 1e-12);
        assert!((request[2] - convert::<f32>(3)).abs() < 1e-12);
        assert_eq!(f.pending(), 2);
        assert_eq!(f.statistics.gaps, 0, "nothing was missing");

        // And the last two.
        let mut rest = [0.0f32; 2];
        f.fill(&mut rest);
        assert!((rest[0] - convert::<f32>(4)).abs() < 1e-12);
        assert!((rest[1] - convert::<f32>(5)).abs() < 1e-12);
        assert_eq!(f.pending(), 0);
        // The total received is counted.
        assert_eq!(f.statistics.received, 5);
        assert_eq!(f.statistics.discarded, 0);
    }

    #[test]
    fn without_samples_device_carries_silence_and_gap_count_if() {
        let mut f = row(100);
        let mut request = [1.5f32; 4];
        f.fill(&mut request);
        assert!(request.iter().all(|s| *s == 0.0), "what is missing is silence");
        assert_eq!(f.statistics.gaps, 1, "one gap (one call without samples)");
        assert_eq!(f.statistics.samples_in_lack, 4);
        assert_eq!(f.statistics.received, 0);
        assert_eq!(f.pending(), 0);
    }

    #[test]
    fn full_row_lays_outside_sample_more_old_and_count_discard() {
        let mut f = row(4);
        // 6 samples into a queue of 4: the first two are dropped.
        assert_eq!(f.push(&[1, 2, 3, 4, 5, 6]), 6);
        assert_eq!(f.pending(), 4);
        assert_eq!(f.statistics.received, 6);
        assert_eq!(f.statistics.discarded, 2);
        let mut request = [0.0f32; 4];
        f.fill(&mut request);
        // The last 4 remain (the queue never grows without bound).
        assert!((request[0] - convert::<f32>(3)).abs() < 1e-12);
        assert!((request[3] - convert::<f32>(6)).abs() < 1e-12);
    }

    #[test]
    fn sample_conversion_follows_cpal() {
        // Silence is the midpoint (or zero) in every type we use.
        assert_eq!(convert::<i16>(0), 0);
        assert_eq!(convert::<i32>(0), 0);
        assert_eq!(convert::<i8>(0), 0);
        assert!((convert::<f32>(0) - 0.0).abs() < 1e-12);
        assert_eq!(convert::<u16>(0), 32_768);
        assert_eq!(convert::<u8>(0), 128);
        // The 16-bit maximum is the target's maximum (at `cpal`'s scale).
        assert_eq!(convert::<i16>(i16::MAX), i16::MAX);
        // dasp's `f32` spans -1.0..1.0 (the maximum is 1/32768 short of 1.0).
        let fmax: f32 = convert::<f32>(i16::MAX);
        let fmin: f32 = convert::<f32>(i16::MIN);
        assert!((fmax - 1.0).abs() <= 1.0 / 32768.0 + 1e-9, "f32(i16::MAX) = {fmax}");
        assert!((fmin + 1.0).abs() <= 1.0 / 32768.0 + 1e-9, "f32(i16::MIN) = {fmin}");
        assert!(fmax > 0.99 && fmin < -0.99, "the f32 scale is not -1..1 ({fmax}, {fmin})");
        assert_eq!(convert::<u16>(i16::MIN), 0);
        assert_eq!(convert::<u16>(i16::MAX), u16::MAX);
    }

    #[test]
    fn error_says_format_request_and_per_default() {
        let error = OutputError::FormatNotSupported {
            request: Format::new(96_000, 2),
            by_default: Format::new(48_000, 2),
        };
        let text = error.to_string();
        assert!(text.contains("96000"), "{text}");
        assert!(text.contains("48000"), "{text}");
        assert_eq!(OutputError::WithoutDevice.to_string(), "there is no sound output device");
    }

    /// The only test that needs a sound card, hence `#[ignore]`.
    ///
    /// ```text
    /// cargo test -p lm24-audio-cpal -- --ignored --nocapture
    /// ```
    ///
    /// It prints the default format, the name of the opened device and the queue counters. It
    /// proves that the device opens, not that anything is heard.
    #[test]
    #[ignore = "needs a sound card"]
    fn device_opens_and_accepts_samples() {
        let mut output = CpalOutput::open().expect("could not open the default output");
        println!(
            "opened '{}', {} Hz, {} channels",
            output.name(),
            output.format().rate,
            output.format().channels
        );
        // Half a second of a 440 Hz tone.
        let rate = output.format().rate as f32;
        let channels = output.format().channels as usize;
        let frames = (rate * 0.5) as usize;
        let mut samples = Vec::with_capacity(frames * channels);
        for i in 0..frames {
            let v = (i as f32 * 440.0 * std::f32::consts::TAU / rate).sin() * 6_000.0 * 0.5;
            for _ in 0..channels {
                samples.push(v as i16);
            }
        }
        output.write(&samples);
        std::thread::sleep(std::time::Duration::from_millis(700));
        let e = output.statistics();
        println!(
            "received {}, discarded {}, gaps {}, missing samples {}",
            e.received, e.discarded, e.gaps, e.samples_in_lack
        );
        assert_eq!(e.received, samples.len() as u64);
    }
}
