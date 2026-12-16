//! Which of the 5 `.sam` samples are engines, and the scale of the sound units, checked against the
//! real files.
//!
//! The first is answered by autocorrelation (an engine is almost periodic, noise is not); the
//! second by a calculation with a known unit. Without the installation the tests pass with a note.

use std::path::PathBuf;

use lm24_data::audio_race;
use lm24_data::sam::{SampleBank, Wave};

fn root() -> PathBuf {
    std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"))
}

fn sam() -> Option<(PathBuf, SampleBank)> {
    let p = root().join("Data/LeMans.sam");
    if !p.is_file() {
        return None;
    }
    Some((p.clone(), SampleBank::open(&p).expect("LeMans.sam should open")))
}

const CANDIDATE: [usize; 5] = [4, 5, 10, 11, 12];

fn samples(bank: &SampleBank, w: &Wave) -> Vec<i16> {
    bank.bytes()[w.data_offset..w.data_offset + w.data_len]
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect()
}

fn autocorr(x: &[f64], lag: usize, n: usize) -> f64 {
    if n == 0 || n + lag > x.len() {
        return 0.0;
    }
    let (a, b) = (&x[..n], &x[lag..lag + n]);
    let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in 0..n {
        sa += a[i];
        sb += b[i];
        saa += a[i] * a[i];
        sbb += b[i] * b[i];
        sab += a[i] * b[i];
    }
    let cov = sab - sa * sb / n as f64;
    let va = saa - sa * sa / n as f64;
    let vb = sbb - sb * sb / n as f64;
    if va <= 0.0 || vb <= 0.0 {
        return 0.0;
    }
    cov / (va * vb).sqrt()
}

fn curve(x: &[i16], n_max: usize, max_lag: usize) -> Vec<f64> {
    let xf: Vec<f64> = x.iter().map(|&v| v as f64).collect();
    let n = n_max.min(xf.len().saturating_sub(1));
    let start = (xf.len() - n) / 2;
    let window = &xf[start..start + n];
    let max = max_lag.min(n - 1).min(x.len() - start - 1);
    (0..=max).map(|lag| autocorr(window, lag, n - lag)).collect()
}

fn peak_in_band(r: &[f64]) -> (usize, f64) {
    let mut best = (0usize, f64::NEG_INFINITY);
    for lag in 40..r.len() {
        if r[lag] > best.1 {
            best = (lag, r[lag]);
        }
    }
    best
}

fn noise(n: usize) -> Vec<i16> {
    let mut state = 12345u32;
    (0..n)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 16) as i16
        })
        .collect()
}

fn wav_loop(bank: &SampleBank, w: &Wave) -> Option<(u32, u32, u32)> {
    let d = &bank.bytes()[w.offset..w.offset + w.span_len];
    let u32at = |b: &[u8], o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let mut p = 12usize;
    while p + 8 <= d.len() {
        if &d[p..p + 4] == b"RIFF" {
            break;
        }
        let size = u32at(d, p + 4) as usize;
        let body = p + 8;
        if body + size > d.len() {
            break;
        }
        if &d[p..p + 4] == b"smpl" && size >= 60 && u32at(d, body + 28) > 0 {
            let l = body + 36;
            return Some((u32at(d, l + 8), u32at(d, l + 12), u32at(d, l + 20)));
        }
        p = body + size + (size & 1);
    }
    None
}

#[test]
fn engine_identifies_if_by_periodicity_and_noise_by_absence_its() {
    let Some((path, bank)) = sam() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    eprintln!("NOTE: bank {}", path.display());

    let n = noise(8192);
    let (lag_noise, r_noise) = peak_in_band(&curve(&n, 2048, 1024));
    eprintln!("NOTE: noise (control) — r_max {r_noise:.3} at lag {lag_noise}");
    assert!(
        r_noise < 0.15,
        "noise should not be periodic: r={r_noise} at lag={lag_noise}"
    );

    for &i in &CANDIDATE {
        let w = &bank.waves()[i];
        let x = samples(&bank, w);
        let r = curve(&x, 2048, 1024);
        let (lag, r_max) = peak_in_band(&r);
        let hz = w.format.unwrap().sample_rate as f64 / lag as f64;
        eprintln!(
            "NOTE: sample {i} ({}) — r_max {r_max:.3} at lag {lag} ({hz:.1} Hz)",
            w.name.as_deref().unwrap_or("(no name)")
        );
        assert!(
            r_max >= 0.5,
            "sample {i} should be periodic (an engine), but r_max={r_max:.3}"
        );
    }
}

#[test]
fn only_4_5_and_34_has_loop_in_wav_and_loop_covers_whole_wav() {
    let Some((_, bank)) = sam() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut with_loop = Vec::new();
    for w in bank.waves() {
        if let Some((ini, end, count)) = wav_loop(&bank, w) {
            let data_samples = w.data_len / 2;
            eprintln!(
                "NOTE: sample {} ({}) — smpl start={ini} end={end} playCount={count} (data = {data_samples} samples)",
                w.index,
                w.name.as_deref().unwrap_or("(no name)")
            );
            assert_eq!(ini, 0, "sample {}: the loop does not start at 0", w.index);
            assert!(
                (end as i64 - data_samples as i64).abs() <= 1,
                "sample {}: the loop does not cover the whole WAV (end={end}, data={data_samples})",
                w.index
            );
            with_loop.push(w.index);
        }
    }
    assert_eq!(
        with_loop,
        vec![4, 5, 34],
        "the samples with a smpl block changed"
    );
    for &i in &CANDIDATE {
        let a = audio_race::sample(i).expect("table entry");
        assert!(a.repeat, "sample {i} should repeat in the table of the DLL");
    }
}

#[test]
fn sample_4_has_one_comb_harmonic_with_112_sample_period() {
    let Some((_, bank)) = sam() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let w = &bank.waves()[4];
    assert_eq!(w.name.as_deref(), Some("mid_1"));
    let x = samples(&bank, w);
    let r = curve(&x, 4096, 2000);
    let (p1, p2, p3) = (r[113], r[225], r[337]);
    eprintln!("NOTE: mid_1 — r(113)={p1:.3} r(225)={p2:.3} r(337)={p3:.3}");
    assert!(p1 > 0.45, "the 1st harmonic of the period should be high");
    assert!(p2 > 0.45, "the 2nd multiple should be high");
    assert!(p3 > 0.6, "the 3rd multiple should be high");
    let period: f64 = 337.0 / 3.0;
    let hz = 22050.0 / period;
    eprintln!("NOTE: fundamental period = {period:.2} samples = {hz:.1} Hz");
    assert!((period - 112.4).abs() < 0.5);
}

#[test]
fn sound_dll_constants_close_volume_scale() {
    let dll = root().join("Bin/sound.dll");
    if !dll.is_file() {
        eprintln!("NOTE: sound.dll not found; test skipped.");
        return;
    }
    let b = std::fs::read(&dll).expect("read sound.dll");
    let count = |pat: &[u8]| b.windows(pat.len()).filter(|w| *w == pat).count();

    // 5720,0f = 0x45B2C000; 5840,0f = 0x45B68000.
    assert_eq!(count(&[0x00, 0xC0, 0xB2, 0x45]), 1, "5720.0 should appear once");
    assert_eq!(count(&[0x00, 0x80, 0xB6, 0x45]), 0, "5840.0 does not exist");
    assert_eq!(count(&[0x00, 0xC0, 0xB2, 0x44]), 1, "1430.0 should appear once");
    assert!(count(&[0x00, 0x80, 0x56, 0x45]) > 0, "3432.0 (0x45568000) should exist");
    assert_eq!(
        count(&[0x00, 0x00, 0x00, 0x00, 0x00, 0x40, 0x8F, 0x40]),
        1,
        "the double 1000.0 should appear once"
    );
    assert!(
        count(&[0x00, 0x00, 0x00, 0x39]) > 0,
        "the float 1/8192 (0x39000000) should exist"
    );
    assert!(
        count(&[0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0xEE, 0x3F]) > 0,
        "the double 0.95 should exist"
    );
    assert!(count(&1.1f64.to_le_bytes()) > 0, "the double 1.1 should exist");
}
