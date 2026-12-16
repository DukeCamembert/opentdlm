//! Tests of `LeMans.sam` (the sample bank) against the real file. Without the installation they
//! pass with a note.

use std::path::PathBuf;

use lm24_data::sam::SampleBank;

fn lemans_sam() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let p = root.join("Data/LeMans.sam");
    p.is_file().then_some(p)
}

/// The `.sam` is 50 standard WAVEs stuck together, each with a mono
/// 16-bit PCM `fmt `; the 50 spans cover the whole file.
#[test]
fn lemans_sam_is_50_standard_waves() {
    let Some(p) = lemans_sam() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let bank = SampleBank::open(&p).expect("LeMans.sam should open");

    assert_eq!(bank.bytes().len(), 5877616, "the size of the .sam changed");
    assert_eq!(bank.waves().len(), 50, "different number of WAVE sub-files");

    let first = &bank.waves()[0];
    assert_eq!(first.offset, 0);
    let last = bank.waves().last().unwrap();
    assert_eq!(last.offset + last.span_len, bank.bytes().len());

    let mut by = std::collections::BTreeMap::new();
    for w in bank.waves() {
        let f = w.format.expect("all should have fmt");
        assert_eq!(f.format_tag, 1, "sample {} is not PCM", w.index);
        assert_eq!(f.channels, 1, "sample {} is not mono", w.index);
        assert_eq!(f.bits_per_sample, 16, "sample {} is not 16-bit", w.index);
        assert!(w.data_len > 0, "sample {} without data", w.index);
        *by.entry(f.sample_rate).or_insert(0usize) += 1;
    }
    eprintln!("NOTE: rates in the .sam: {by:?}");
    assert_eq!(by.get(&22050), Some(&40), "number of samples at 22 050 Hz");
    assert_eq!(by.get(&44100), Some(&9), "number of samples at 44 100 Hz");
    assert_eq!(by.get(&11025), Some(&1), "number of samples at 11 025 Hz");

    assert_eq!(first.riff_size, 109832);
    assert_eq!(first.format.unwrap().sample_rate, 22050);
    assert_eq!(first.data_len, 109796);
    assert!((first.duration_seconds() - 2.4898).abs() < 0.001);

    eprintln!(
        "NOTE: .sam — {} bytes of samples in 50 WAVEs, total duration {:.1}s",
        bank.total_data_bytes(),
        bank.total_duration_seconds()
    );
    assert_eq!(bank.total_data_bytes(), 5871998, "the total of sample bytes changed");
}

#[test]
fn lemans_sam_samples_are_named() {
    let Some(p) = lemans_sam() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let bank = SampleBank::open(&p).unwrap();
    let named: Vec<(usize, String)> = bank
        .waves()
        .iter()
        .filter_map(|w| w.name.clone().map(|n| (w.index, n)))
        .collect();
    eprintln!("NOTE: named samples: {named:?}");
    assert_eq!(named.len(), 10, "different number of samples with INAM");
    for expect in ["mid_1", "high_1", "911_idle", "911_mid", "911_high", "4x4_2_idle", "4x4_2_mid", "fall_2"] {
        assert!(
            named.iter().any(|(_, n)| n == expect),
            "the sample named {expect:?} is missing"
        );
    }
    let software = bank
        .waves()
        .iter()
        .filter_map(|w| w.software.clone())
        .next()
        .expect("there should be an ISFT");
    assert_eq!(software, "Sound Forge 4.0");
}
