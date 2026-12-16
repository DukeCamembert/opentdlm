//! Tests of the `.avi` videos against the real files, read as a stream (no cache). Those that need
//! the decoder are skipped with a note when FFmpeg is not available.
//!
//! `flag0.avi` is raw BI_RGB and decodes without FFmpeg. The audio of the two intro files is PCM,
//! read by this crate.

use std::path::PathBuf;
use std::process::Command;

use lm24_data::video_avi::{
    write_png, extract_audio, search_ffmpeg, VideoError,
    VideoFlow, AudioSource, InfoAvi,
};

fn avi_dir() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let dir = root.join("Data").join("avi");
    dir.is_dir().then_some(dir)
}

fn avi(name: &str) -> Option<PathBuf> {
    let p = avi_dir()?.join(name);
    p.is_file().then_some(p)
}


#[test]
fn flag0_is_raw_rgb_100x50_30fps() {
    let Some(p) = avi("flag0.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("flag0.avi should open");
    assert_eq!((info.width, info.height), (100, 50));
    assert_eq!(info.compression, 0, "flag0.avi should be BI_RGB (compression 0)");
    assert!(info.is_raw());
    assert_eq!(info.bits_per_pixel, 32);
    assert_eq!(info.header_frames, 100);
    assert!((info.fps() - 30.0).abs() < 0.01, "measured fps: {}", info.fps());
    assert!(info.audio.is_none(), "the flags have no audio (measured)");
}

#[test]
fn info_is_iv50_640x480_15fps_with_pcm_audio() {
    let Some(p) = avi("info.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("info.avi should open");
    assert_eq!((info.width, info.height), (640, 480));
    assert!(info.codec_text().eq_ignore_ascii_case("iv50"), "codec: {}", info.codec_text());
    assert!(!info.is_raw());
    assert_eq!(info.header_frames, 112);
    assert!((info.fps() - 15.0).abs() < 0.01);
    let a = info.audio.as_ref().expect("info.avi has audio (measured)");
    assert!(a.is_pcm());
    assert_eq!((a.rate, a.channels, a.bits), (22_050, 2, 16));
}

#[test]
fn intro_audio_is_pcm_u8_mono() {
    let Some(p) = avi("pc_LM_int.AVI") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("pc_LM_int.AVI should open");
    let a = info.audio.as_ref().expect("the intro has audio (measured)");
    assert!(a.is_pcm());
    assert_eq!((a.rate, a.channels, a.bits), (22_050, 1, 8));
}

#[test]
fn the_63_avio_has_only_two_with_audio_and_two_are_pcm() {
    let Some(dir) = avi_dir() else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let mut total = 0usize;
    let mut with_audio = 0usize;
    let mut pcm16_est = 0usize;
    let mut pcm8_mono = 0usize;
    let mut not_pcm = 0usize;
    for e in std::fs::read_dir(&dir).expect("Data\\avi should exist").flatten() {
        let p = e.path();
        if !p.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("avi")) {
            continue;
        }
        total += 1;
        let Ok(info) = InfoAvi::open(&p) else { continue };
        if let Some(a) = &info.audio {
            with_audio += 1;
            if !a.is_pcm() {
                not_pcm += 1;
            } else if a.bits == 16 && a.channels == 2 {
                pcm16_est += 1;
            } else if a.bits == 8 && a.channels == 1 {
                pcm8_mono += 1;
            }
        }
    }
    eprintln!(
        "NOTE: {total} .avi: {with_audio} with audio ({pcm16_est} pcm_s16le stereo, {pcm8_mono} pcm_u8 mono, {not_pcm} non-PCM)"
    );
    assert_eq!(total, 63, "the installation should have 63 .avi");
    assert_eq!(with_audio, 2, "only info.avi and pc_LM_int.AVI have audio (measured)");
    assert_eq!(pcm16_est, 1);
    assert_eq!(pcm8_mono, 1);
    assert_eq!(not_pcm, 0, "there is no Indeo Audio in this installation (measured)");
}

#[test]
fn a_short_file_is_an_error_and_not_a_panic() {
    let e = InfoAvi::from_bytes(b"RIFF").expect_err("4 bytes are not an AVI");
    assert!(matches!(e, VideoError::NotAnAvi { .. }), "{e}");
    let e = InfoAvi::from_bytes(b"RIFF\x10\x00\x00\x00AVI LIST").expect_err("no hdrl/strl");
    assert!(matches!(e, VideoError::WithoutVideoFlow), "{e}");
}


#[test]
fn without_a_decoder_an_iv50_stream_says_why() {
    let Some(p) = avi("info.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let e = VideoFlow::open(&p, None).expect_err("without FFmpeg there is no IV50");
    match &e {
        VideoError::WithoutDecoder { searched, codec } => {
            assert!(codec.eq_ignore_ascii_case("iv50"), "codec in the error: {codec}");
            assert!(!searched.is_empty());
        }
        other => panic!("unexpected error: {other}"),
    }
    let text = e.to_string();
    assert!(text.contains("iv50") || text.contains("IV50"), "{text}");
    assert!(text.contains("without video"), "{text}");
}

#[test]
fn raw_flag0_streams_without_any_decoder() {
    let Some(p) = avi("flag0.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let mut flow = VideoFlow::open(&p, None).expect("BI_RGB does not need FFmpeg");
    assert_eq!((flow.width(), flow.height()), (100, 50));

    let first = flow.next().unwrap().expect("first frame");
    assert_eq!(first.len(), 100 * 50 * 4);
    assert!(first.chunks(4).all(|px| px[3] == 255), "opaque alpha");
    let mut last = first.clone();
    let mut n = 1u64;
    while let Some(q) = flow.next().unwrap() {
        last = q;
        n += 1;
    }
    assert_eq!(n, 100, "the avih says 100 and the movi has 100");
    assert_ne!(first, last, "the flag moves from the 1st to the last frame");
    assert_eq!(flow.counted(), 100);

    flow.restart().expect("restart");
    assert_eq!(flow.counted(), 0);
    let from_new = flow.next().unwrap().expect("1st frame of the 2nd cycle");
    assert_eq!(from_new, first);
}

#[test]
fn pcm_audio_of_info_matches_the_movi_bytes() {
    let Some(p) = avi("info.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("info.avi");
    let mut font = AudioSource::open(&p, &info, None)
        .expect("PCM does not need FFmpeg")
        .expect("info.avi has audio");
    assert_eq!((font.rate(), font.channels()), (22_050, 2));

    let mut our = Vec::new();
    while let Some(block) = font.next().expect("read audio") {
        our.extend_from_slice(&block);
    }

    let data = std::fs::read(&p).expect("read the whole info.avi (2 MB)");
    let mut expected = Vec::new();
    let mut p_ = 12usize;
    while p_ + 8 <= data.len() {
        let id = &data[p_..p_ + 4];
        let n = u32::from_le_bytes([data[p_ + 4], data[p_ + 5], data[p_ + 6], data[p_ + 7]]) as usize;
        let (d0, d1) = (p_ + 8, p_ + 8 + n);
        if d1 > data.len() {
            break;
        }
        if id == b"LIST" && &data[d0..d0 + 4] == b"movi" {
            let mut q = d0 + 4;
            while q + 8 <= d1 {
                let idq = &data[q..q + 4];
                let nq = u32::from_le_bytes([data[q + 4], data[q + 5], data[q + 6], data[q + 7]]) as usize;
                let (a0, a1) = (q + 8, q + 8 + nq);
                if a1 > d1 {
                    break;
                }
                if &idq[2..4] == b"wb" {
                    for pair in data[a0..a1].chunks_exact(2) {
                        expected.push(i16::from_le_bytes([pair[0], pair[1]]));
                    }
                }
                q = a1 + (nq & 1);
            }
        }
        p_ = d1 + (n & 1);
    }
    assert!(!expected.is_empty(), "info.avi should have audio");
    assert_eq!(our.len(), expected.len(), "number of samples");
    assert_eq!(our, expected, "the samples must be those of the movi, in order");
}

#[test]
fn pcm_audio_matches_ffmpeg_when_a_decoder_is_available() {
    let Some(p) = avi("info.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let Some(ff) = search_ffmpeg() else {
        eprintln!("NOTE: FFmpeg missing — test of the audio against FFmpeg skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("info.avi");
    let mut font = AudioSource::open(&p, &info, Some(&ff))
        .expect("open audio")
        .expect("has audio");
    let mut our: Vec<u8> = Vec::new();
    while let Some(block) = font.next().expect("read audio") {
        for s in &block {
            our.extend_from_slice(&s.to_le_bytes());
        }
    }
    let output = Command::new(ff.path())
        .args(["-nostdin", "-hide_banner", "-v", "error", "-i"])
        .arg(&p)
        .args(["-map", "0:a:0", "-f", "s16le", "-"])
        .output()
        .expect("run FFmpeg");
    assert!(output.status.success(), "FFmpeg failed: {:?}", String::from_utf8_lossy(&output.stderr));
    eprintln!(
        "NOTE: audio of info.avi — ours {} B, FFmpeg {} B",
        our.len(),
        output.stdout.len()
    );
    assert_eq!(our.len(), output.stdout.len(), "number of audio bytes");
    assert_eq!(our, output.stdout, "our PCM differs from FFmpeg's");
}

#[test]
fn intro_audio_goes_through_the_list_rec_groups() {
    let Some(p) = avi("pc_LM_int.AVI") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("pc_LM_int.AVI");
    let mut font = AudioSource::open(&p, &info, None)
        .expect("PCM does not need FFmpeg")
        .expect("the intro has audio");
    assert_eq!((font.rate(), font.channels()), (22_050, 1));
    let mut samples = Vec::new();
    while samples.len() < 50_000 {
        match font.next().expect("read audio") {
            Some(block) => samples.extend(block),
            None => break,
        }
    }
    assert!(samples.len() >= 50_000, "too few samples: {}", samples.len());
    assert!(samples.iter().all(|s| s % 256 == 0), "wrong u8 conversion");
    assert!(samples.iter().any(|s| *s != 0), "audio all zeros");
}

#[test]
fn intro_audio_matches_ffmpeg_when_a_decoder_is_available() {
    let Some(p) = avi("pc_LM_int.AVI") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let Some(ff) = search_ffmpeg() else {
        eprintln!("NOTE: FFmpeg missing — test of the intro audio against FFmpeg skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("pc_LM_int.AVI");
    let mut font = AudioSource::open(&p, &info, Some(&ff))
        .expect("open audio")
        .expect("has audio");
    let mut our: Vec<u8> = Vec::new();
    while let Some(block) = font.next().expect("read audio") {
        for s in &block {
            our.extend_from_slice(&s.to_le_bytes());
        }
    }
    let output = Command::new(ff.path())
        .args(["-nostdin", "-hide_banner", "-v", "error", "-i"])
        .arg(&p)
        .args(["-map", "0:a:0", "-f", "s16le", "-"])
        .output()
        .expect("run FFmpeg");
    assert!(output.status.success(), "FFmpeg failed: {:?}", String::from_utf8_lossy(&output.stderr));
    eprintln!(
        "NOTE: intro audio — ours {} B, FFmpeg {} B ({} samples/channel)",
        our.len(),
        output.stdout.len(),
        our.len() / 2
    );
    assert_eq!(our.len(), output.stdout.len(), "number of intro audio bytes");
    assert_eq!(our, output.stdout, "our u8 PCM of the intro differs from FFmpeg's");
}

#[test]
fn a_video_without_audio_is_not_an_error() {
    let Some(p) = avi("flag0.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("flag0.avi");
    assert!(AudioSource::open(&p, &info, None).expect("not an error").is_none());
    let e = extract_audio(&p, &std::env::temp_dir().join("lm24-nunca.wav"))
        .expect_err("without audio there is no WAV");
    assert!(matches!(e, VideoError::WithoutAudioFlow), "{e}");
}

#[test]
fn extract_audio_writes_wav_the_owner_can_listen_to() {
    let Some(p) = avi("info.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let destination = std::env::temp_dir().join(format!("lm24-video-audio-test-{}.wav", std::process::id()));
    let r = extract_audio(&p, &destination).expect("extract the audio of info.avi");
    assert_eq!((r.rate, r.channels), (22_050, 2));
    assert!(r.samples_per_channel > 22_050, "less than 1 s of audio: {}", r.samples_per_channel);
    eprintln!(
        "NOTE: WAV {} — {} samples/channel, {} Hz, {} channels, source: {}",
        destination.display(),
        r.samples_per_channel,
        r.rate,
        r.channels,
        r.origin
    );
    let bytes = std::fs::read(&destination).expect("the WAV should exist");
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let data = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
    assert_eq!(data, r.samples_per_channel as usize * 2 * r.channels as usize);
    assert_eq!(bytes.len(), 44 + data);
    let _ = std::fs::remove_file(&destination);
}


#[test]
fn iv50_streams_all_frames_when_a_decoder_is_available() {
    let Some(p) = avi("info.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let Some(ff) = search_ffmpeg() else {
        eprintln!(
            "NOTE: FFmpeg not found (LM24_FFMPEG/PATH) — IV50 test skipped; `without_a_decoder_an_iv50_stream_says_why` covers that path"
        );
        return;
    };
    eprintln!("NOTE: decoding with {}", ff.version().expect("ffmpeg -version"));
    let mut flow = VideoFlow::open(&p, Some(&ff)).expect("info.avi should open");
    assert_eq!((flow.width(), flow.height()), (640, 480));
    let first = flow.next().unwrap().expect("first frame");
    assert_eq!(first.len(), 640 * 480 * 4);
    let mut middle = first.clone();
    let mut n = 1u64;
    while let Some(q) = flow.next().unwrap() {
        if n == 56 {
            middle = q.clone();
        }
        n += 1;
    }
    assert_eq!(n, 112, "the avih says 112 and the stream gave 112");
    assert_ne!(first, middle, "the video has movement");
    assert!(first != middle);
}

#[test]
fn car_video_header_is_iv50_160x120() {
    let Some(p) = avi("1.avi") else {
        eprintln!("NOTE: no game installation; test skipped");
        return;
    };
    let info = InfoAvi::open(&p).expect("1.avi should open");
    assert_eq!((info.width, info.height), (160, 120));
    assert!(info.codec_text().eq_ignore_ascii_case("iv50"));
    assert_eq!(info.header_frames, 164);
    assert!((info.fps() - 30.0).abs() < 0.01);
    assert!(info.audio.is_none(), "the car videos have no audio (measured)");
}

#[test]
fn writes_a_valid_png() {
    let destination = std::env::temp_dir().join(format!("lm24-video-test-{}.png", std::process::id()));
    let rgba = vec![255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
    write_png(&destination, 2, 2, &rgba).expect("the PNG should be written");
    let bytes = std::fs::read(&destination).expect("the PNG should exist");
    assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert!(bytes.windows(4).any(|w| w == b"IHDR"));
    assert!(bytes.windows(4).any(|w| w == b"IEND"));
    let _ = std::fs::remove_file(&destination);
}
