//! Engine sound per car in the real files: `SAMPLESET` in `lmcars.ls`, the `.trk` table and
//! `LeMans.sam`. Skipped without a game installation.

use std::path::PathBuf;

use lm24_data::engine_audio::{sets_per_model, RegimeThresholds, SampleTable};
use lm24_data::ls::LevelScript;
use lm24_data::sam::SampleBank;
use lm24_engine::audio::{Scene, Format, CarEngine, WavOutput};

fn data() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let d = root.join("Data");
    d.is_dir().then_some(d)
}

/// LMCAR01 (set 0) and LMCAR32 (set 4) play different samples.
#[test]
fn different_set_cars_play_different_samples_in_real_files() {
    let Some(d) = data() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let ls = LevelScript::open(d.join("lmcars").join("lmcars.ls")).expect("lmcars.ls");
    let sets = sets_per_model(&ls);
    let table = SampleTable::from_data_folder(&d, None).expect("table of the .trk");
    let bank = SampleBank::open(d.join("LeMans.sam")).expect("LeMans.sam");
    let open = |model: &str, id: usize| {
        let c = *sets.get(model).unwrap_or_else(|| panic!("{model} without SAMPLESET"));
        CarEngine::from_bank(&bank, &table, id, c, RegimeThresholds::default(), 7000)
            .unwrap_or_else(|| panic!("{model}: set {c} does not open"))
    };
    let a = open("LMCAR01", 0);
    let b = open("LMCAR32", 1);
    assert_eq!((a.set, b.set), (0, 4));
    assert_eq!(a.voices.clone().map(|v| v.index), [0, 1, 2]);
    assert_eq!(b.voices.clone().map(|v| v.index), [12, 13, 14]);
    for k in 0..3 {
        assert_ne!(a.voices[k].samples, b.voices[k].samples, "voice {k}");
    }
    for (name, m) in [("LMCAR01", &a), ("LMCAR32", &b)] {
        let mut m = m.clone();
        for rpm in [750, 3000, 5000, 6500, 7000] {
            m.set(rpm, 0x1000, [0.0; 3]);
            eprintln!(
                "NOTE: {name} rpm {rpm}: pitch {:?} Hz, volumes {:?}",
                m.frequencies(),
                m.mix.volumes
            );
        }
    }

    let mut scene = Scene::new(Format::FROM_ORIGINAL);
    let mut m = a;
    m.set(5000, 0x800, [0.0, 0.0, 1000.0]);
    scene.cars.push(m);
    let mut output = WavOutput::new(Format::FROM_ORIGINAL);
    scene.play(&mut output, 22_050, 1);
    assert!(output.peak() > 0, "peak {}", output.peak());
}
