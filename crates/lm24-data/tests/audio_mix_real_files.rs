//! Mixer tests ([`lm24_data::audio_mix`]): the pure maths (saturation, resampling, attenuation,
//! panning, `.wav` header) and a mix with the real files of the installation.
//!
//! The game files are read at runtime; without them those tests pass with a note, and the
//! pure-maths ones always run.
//!
//! Distance attenuation follows the rule of `sound.dll`: `min(1, reference / distance)`
//! (`FUN_10003360`, `0x10003360`).

use std::path::PathBuf;

use lm24_data::audio_mix::{self, Listener, Voice};
use lm24_data::cav::{Cav, CAV_RATE};
use lm24_data::sam::SampleBank;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn cav_files() -> Option<Vec<PathBuf>> {
    let dir = game_root()?.join("Data/Commentary/English");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("cav"))
        .collect();
    v.sort();
    (!v.is_empty()).then_some(v)
}

/// O `LeMans.sam`.
fn sam_path() -> Option<PathBuf> {
    let p = game_root()?.join("Data/LeMans.sam");
    p.is_file().then_some(p)
}

fn cav_samples(path: &PathBuf) -> Vec<i16> {
    Cav::open(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .samples()
        .collect()
}


#[test]
fn strong_voices_saturate_instead_of_wrapping() {
    let max = vec![i16::MAX; 512];
    let min = vec![i16::MIN; 512];

    let mut voices: Vec<Voice<'_>> = (0..8).map(|_| Voice::new(&max, 22050, 1.0)).collect();
    let out = audio_mix::mix(&mut voices, 22050, 512);
    assert_eq!(out.len(), 512);
    assert!(
        out.iter().all(|&s| s == i16::MAX),
        "8 voices at maximum should saturate at +32 767"
    );
    assert_ne!(out[0], (8i32 * 32767) as i16, "the sum wrapped around (overflow)");

    let mut voices: Vec<Voice<'_>> = (0..8).map(|_| Voice::new(&min, 22050, 1.0)).collect();
    let out = audio_mix::mix(&mut voices, 22050, 512);
    assert!(out.iter().all(|&s| s == i16::MIN), "8 voices at minimum saturate at −32 768");

    let mut voices: Vec<Voice<'_>> = vec![
        Voice::new(&max, 22050, 1.0),
        Voice::new(&max, 22050, 1.0),
        Voice::new(&max, 22050, 1.0),
        Voice::new(&max, 22050, 1.0),
        Voice::new(&max, 22050, 1.0),
        Voice::new(&max, 22050, 1.0),
        Voice::new(&max, 22050, 1.0),
        Voice::new(&min, 22050, 1.0),
    ];
    let out = audio_mix::mix(&mut voices, 22050, 512);
    assert!(out.iter().all(|&s| s == i16::MAX), "7 loud + 1 quiet saturates at the top");
}

#[test]
fn to_i16_saturates_and_rounds() {
    assert_eq!(audio_mix::to_i16(0.0), 0);
    assert_eq!(audio_mix::to_i16(1.4), 1);
    assert_eq!(audio_mix::to_i16(-1.6), -2);
    assert_eq!(audio_mix::to_i16(1e9), i16::MAX);
    assert_eq!(audio_mix::to_i16(-1e9), i16::MIN);
    assert_eq!(audio_mix::to_i16(f32::NAN), 0, "an invalid value becomes silence");
}


#[test]
fn resampling_22050_to_48000_gives_the_right_length() {
    let Some(files) = cav_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let samples = cav_samples(&files[0]);
    let n = samples.len();
    let exact = n as f64 * 48000.0 / 22050.0;
    let frames = exact.round() as usize;

    let mut voices = vec![Voice::new(&samples, CAV_RATE, 1.0)];
    let out = audio_mix::mix(&mut voices, 48000, frames);
    assert_eq!(out.len(), frames, "the buffer must have the requested length");
    assert!(
        (voices[0].cursor - n as f64).abs() < 2.0,
        "the voice should have been read to the end (cursor {} of {n})",
        voices[0].cursor
    );
    assert!(
        out.iter().any(|&s| s != 0),
        "resampling real speech cannot give silence"
    );
    eprintln!(
        "NOTE: {} → {n} samples at 22 050 Hz resampled to {frames} at 48 000 Hz",
        files[0].file_name().unwrap().to_string_lossy()
    );
}

#[test]
fn a_resampled_ramp_stays_monotone() {
    let ramp: Vec<i16> = (0..=200).collect();
    let mut last = f32::MIN;
    let mut cursor = 0.0f64;
    while cursor < 199.0 {
        let value = audio_mix::resample_linear(&ramp, cursor);
        assert!(
            value >= last - 1e-6,
            "the ramp stopped being monotonic at {cursor}: {value} < {last}"
        );
        last = value;
        cursor += 0.37;
    }

    assert!((audio_mix::resample_linear(&ramp, 1.5) - 1.5).abs() < 1e-6);
    assert_eq!(audio_mix::resample_linear(&ramp, -3.0), 0.0);
    assert_eq!(audio_mix::resample_linear(&ramp, 1e9), 200.0);
    assert_eq!(audio_mix::resample_linear(&[], 5.0), 0.0, "an empty sample is silence");
}


#[test]
fn distance_attenuation_is_one_until_the_reference() {
    let r = 5720.0;
    assert_eq!(audio_mix::distance_attenuation(0.0, r), 1.0, "at distance 0");
    assert!(
        audio_mix::distance_attenuation(0.0, r).is_finite(),
        "0/0 must not give NaN"
    );
    assert_eq!(audio_mix::distance_attenuation(r, r), 1.0, "at the reference distance");
    assert_eq!(audio_mix::distance_attenuation(r * 0.5, r), 1.0, "inside the reference");
    assert_eq!(audio_mix::distance_attenuation(1.0, 42.0), 1.0, "whatever the reference");
    assert_eq!(audio_mix::distance_attenuation(-3.0, r), 1.0, "a negative distance does not blow up");

    assert_eq!(audio_mix::DEFAULT_REFERENCE_DISTANCE, r);
}

#[test]
fn distance_attenuation_is_half_at_twice_the_reference() {
    let r = 5720.0;
    assert!((audio_mix::distance_attenuation(2.0 * r, r) - 0.5).abs() < 1e-6);
    assert!((audio_mix::distance_attenuation(10.0 * r, r) - 0.1).abs() < 1e-6);
    assert_eq!(audio_mix::distance_attenuation(1.0, 1.0), 1.0, "d = reference → 1.0");
    let far = audio_mix::distance_attenuation(1e9, r);
    assert!(far > 0.0 && far < 1e-5, "very far → almost 0 (got {far})");
}

#[test]
fn distance_attenuation_never_rises_and_stays_in_0_1() {
    let r = 5720.0;
    let mut prev = audio_mix::distance_attenuation(0.0, r);
    for i in 1..=400 {
        let d = i as f32 * 100.0;
        let a = audio_mix::distance_attenuation(d, r);
        assert!(a <= prev, "the attenuation rose at d={d}: {a} > {prev}");
        assert!((0.0..=1.0).contains(&a), "the attenuation must be in 0..=1: {a}");
        prev = a;
    }
    assert!(
        prev < 0.2,
        "at 40 000 units (≈7× the reference) it should already be low: {prev}"
    );
}

#[test]
fn distance_attenuation_handles_zero_reference_and_not_number() {
    assert_eq!(audio_mix::distance_attenuation(10.0, 0.0), 0.0);
    assert_eq!(audio_mix::distance_attenuation(0.0, 0.0), 1.0, "0/0 → 1.0, never NaN");
    assert_eq!(audio_mix::distance_attenuation(-5.0, 0.0), 1.0);
    assert_eq!(audio_mix::distance_attenuation(f32::NAN, 1.0), 1.0);
    assert_eq!(audio_mix::distance_attenuation(1.0, f32::NAN), 1.0);
    assert_eq!(audio_mix::distance_attenuation(f32::INFINITY, 5720.0), 0.0);
    assert_eq!(audio_mix::distance_attenuation(10.0, -5720.0), 0.0, "negative reference → 0");
}

#[test]
fn pan_follows_the_side_of_the_source() {
    let listener = Listener::at([0.0, 0.0, 0.0]);
    let value = |p| audio_mix::pan_in_hundredths(p, &listener);

    assert_eq!(value([2000.0, 0.0, 0.0]), 10_000);
    assert_eq!(value([-2000.0, 0.0, 0.0]), -10_000);
    assert_eq!(audio_mix::pan([2000.0, 0.0, 0.0], &listener), (0.0, 1.0));
    assert_eq!(audio_mix::pan([-2000.0, 0.0, 0.0], &listener), (1.0, 0.0));

    assert_eq!(audio_mix::pan([0.0, 0.0, 0.0], &listener), (1.0, 1.0), "at the centre");
    assert_eq!(audio_mix::pan([500.0, 0.0, 0.0], &listener), (1.0, 1.0), "closer than 572");
    assert_eq!(value([0.0, 0.0, -2000.0]), 0, "in front");
    assert_eq!(value([0.0, 0.0, 2000.0]), 0, "behind");

    for z in [-2000.0, 2000.0] {
        assert!((value([2000.0, 900.0, z]) - 5000).abs() <= 1);
    }

    let turned = listener.with_right([0.0, 0.0, 1.0]).with_front([1.0, 0.0, 0.0]);
    assert_eq!(audio_mix::pan_in_hundredths([0.0, 0.0, 5000.0], &turned), 10_000);
}


#[test]
fn voices_advance_their_cursor_and_stop_at_the_end() {
    let samples: Vec<i16> = (0..100).collect();
    let mut voices = vec![Voice::new(&samples, 22050, 1.0)];

    let out = audio_mix::mix(&mut voices, 22050, 1000);
    assert_eq!(out.len(), 1000, "the buffer always has the requested length");
    assert!(voices[0].finished(), "the voice should have ended");
    assert!(
        (voices[0].cursor - 100.0).abs() < 1e-9,
        "the cursor should stop at the end (100), not at {}",
        voices[0].cursor
    );

    let out2 = audio_mix::mix(&mut voices, 22050, 16);
    assert!(out2.iter().all(|&s| s == 0), "a finished voice cannot sound again");
}

#[test]
fn a_voice_starting_later_leaves_silence_before() {
    let samples = vec![i16::MAX / 2; 64];
    let mut voices = vec![Voice::new(&samples, 22050, 1.0).starting_at(100)];

    let out = audio_mix::mix(&mut voices, 22050, 200);
    assert!(out[..100].iter().all(|&s| s == 0), "before it starts it must be silence");
    assert!(
        out[100..164].iter().all(|&s| s > 0),
        "while the voice plays there is signal"
    );
    assert!(
        out[164..].iter().all(|&s| s == 0),
        "after the voice ends it is silence again"
    );
}

#[test]
fn empty_or_zero_rate_voices_are_ignored() {
    let empty: Vec<i16> = Vec::new();
    let samples = vec![i16::MAX; 8];
    let mut voices = vec![
        Voice::new(&empty, 22050, 1.0),
        Voice::new(&samples, 0, 1.0),
        Voice::new(&samples, 22050, 1.0),
    ];
    let out = audio_mix::mix(&mut voices, 22050, 8);
    assert!(out.iter().all(|&s| s == i16::MAX), "only the valid voice should add");
    assert!(audio_mix::mix_with(&mut voices, 0, 1, 8).is_empty());
}


#[test]
fn wav_header_is_a_valid_riff_mono16() {
    let samples: Vec<i16> = (0..100).map(|i| i as i16 - 50).collect();
    let b = audio_mix::wav_bytes(&samples, 22050, 1);

    assert_eq!(b.len(), 44 + samples.len() * 2);
    assert_eq!(&b[0..4], b"RIFF");
    assert_eq!(
        u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
        (36 + samples.len() * 2) as u32
    );
    assert_eq!(&b[8..12], b"WAVE");
    assert_eq!(&b[12..16], b"fmt ");
    assert_eq!(u32::from_le_bytes([b[16], b[17], b[18], b[19]]), 16);
    assert_eq!(u16::from_le_bytes([b[20], b[21]]), 1, "PCM format");
    assert_eq!(u16::from_le_bytes([b[22], b[23]]), 1, "mono");
    assert_eq!(u32::from_le_bytes([b[24], b[25], b[26], b[27]]), 22050);
    assert_eq!(u32::from_le_bytes([b[28], b[29], b[30], b[31]]), 22050 * 2, "bytes/s");
    assert_eq!(u16::from_le_bytes([b[32], b[33]]), 2, "block alignment");
    assert_eq!(u16::from_le_bytes([b[34], b[35]]), 16, "bits");
    assert_eq!(&b[36..40], b"data");
    assert_eq!(
        u32::from_le_bytes([b[40], b[41], b[42], b[43]]),
        (samples.len() * 2) as u32
    );
    assert_eq!(i16::from_le_bytes([b[44], b[45]]), samples[0]);
    assert_eq!(i16::from_le_bytes([b[46], b[47]]), samples[1]);
}

#[test]
fn pcm16_reads_conversion_is_little_endian_signed() {
    assert_eq!(audio_mix::pcm16_le_samples(&[0x00, 0x00]), vec![0]);
    assert_eq!(audio_mix::pcm16_le_samples(&[0xFF, 0x7F]), vec![i16::MAX]);
    assert_eq!(audio_mix::pcm16_le_samples(&[0x00, 0x80]), vec![i16::MIN]);
    assert_eq!(audio_mix::pcm16_le_samples(&[0x01, 0x00, 0xFF]), vec![1], "half a byte lost");
    assert!(audio_mix::pcm16_le_samples(&[]).is_empty());
}


#[test]
fn mixing_real_cavs_gives_the_requested_length() {
    let Some(files) = cav_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let loaded: Vec<Vec<i16>> = files.iter().take(3).map(cav_samples).collect();
    assert_eq!(loaded.len(), 3);

    let mut voices: Vec<Voice<'_>> = loaded
        .iter()
        .map(|s| Voice::new(s, CAV_RATE, 0.5))
        .collect();
    let frames = 20_000;
    let out = audio_mix::mix(&mut voices, CAV_RATE, frames);
    assert_eq!(out.len(), frames, "requested length");
    assert!(out.iter().any(|&s| s != 0), "the mix cannot be silence");

    let s = &loaded[0];
    let mut one = vec![Voice::new(s, CAV_RATE, 1.0)];
    let single = audio_mix::mix(&mut one, CAV_RATE, frames);
    let mut two = vec![
        Voice::new(s, CAV_RATE, 1.0),
        Voice::new(s, CAV_RATE, 1.0),
    ];
    let double = audio_mix::mix(&mut two, CAV_RATE, frames);

    let mut saturated = 0usize;
    for i in 0..frames {
        let expected = audio_mix::to_i16(single[i] as f32 * 2.0);
        assert_eq!(
            double[i], expected,
            "at {i}: the sum gave {} instead of {expected} (overflow?)",
            double[i]
        );
        if double[i] == i16::MAX {
            saturated += 1;
        }
    }

    let peak = single.iter().map(|s| s.unsigned_abs()).max().unwrap();
    eprintln!(
        "NOTE: {} — peak {peak}; doubled it saturates in {saturated} of {frames} samples; 3 lines at half strength give the {frames} requested samples",
        files[0].file_name().unwrap().to_string_lossy()
    );
    assert!(peak > 16_383, "a quiet line was chosen: peak {peak}");
    assert!(saturated > 0, "doubling a line with peak {peak} had to saturate");
}

#[test]
fn lemans_sam_opens_and_matches_the_sam_test_durations() {
    let Some(path) = sam_path() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let bank = SampleBank::open(&path).expect("LeMans.sam should open");

    assert_eq!(bank.waves().len(), 50, "the .sam is 50 WAVEs stuck together");
    assert_eq!(bank.total_data_bytes(), 5_871_998, "sum of the `data` chunks");
    let total = bank.total_duration_seconds();
    eprintln!("NOTE: total duration of the .sam = {total:.3} s (sam_real_files says ≈111.3 s)");
    assert!(
        (total - 111.302).abs() < 0.02,
        "sum of the durations in the .sam: {total:.3} s (expected 111.302)"
    );

    let w = bank
        .waves()
        .iter()
        .find(|w| w.name.as_deref() == Some("911_idle"))
        .expect("the sample 911_idle should exist");
    let fmt = w.format.expect("911_idle should have fmt");
    let samples = audio_mix::pcm16_le_samples(&bank.bytes()[w.data_offset..w.data_offset + w.data_len]);
    assert!(!samples.is_empty(), "the `data` body cannot be empty");
    assert_eq!(fmt.channels, 1);
    assert_eq!(fmt.bits_per_sample, 16);

    let mut voices = vec![Voice::new(&samples, fmt.sample_rate, 1.0)];
    let out = audio_mix::mix(&mut voices, 48000, 4096);
    assert_eq!(out.len(), 4096);
    assert!(out.iter().any(|&s| s != 0), "the 911 engine cannot be silence");
    eprintln!(
        "NOTE: 911_idle — {} samples at {} Hz ({:.3} s) → 4 096 samples at 48 000 Hz",
        samples.len(),
        fmt.sample_rate,
        samples.len() as f64 / fmt.sample_rate as f64
    );
}
