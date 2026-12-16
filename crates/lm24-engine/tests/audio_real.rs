//! Race sound tests against the installed game files, read at run time. Without a game installation
//! they are skipped. Nothing is written to the game folder.
//!
//! They check that `LeMans.sam` opens and its engine samples are 16-bit PCM, that the mixed engine
//! is audible and loops without gaps, that pitch rises with rpm, and that commentary lines from
//! `Comment.dat` play.

use std::path::PathBuf;

use lm24_data::audio_race::{self, CommentIndex};
use lm24_data::sam::SampleBank;

use lm24_engine::audio::{
    self, Scene, Format, Commentary, Engine, WavOutput, CANDIDATE_ENGINE, ENGINE_CUT,
};

fn root() -> Option<PathBuf> {
    let root = lm24_core::game_dir::root();
    lm24_core::game_dir::exists(&root).then_some(root)
}

fn bank() -> Option<SampleBank> {
    let root = root()?;
    let path = lm24_core::game_dir::data_dir(&root).join("LeMans.sam");
    match SampleBank::open(&path) {
        Ok(b) => Some(b),
        Err(e) => {
            eprintln!("[skip] could not open {}: {e}", path.display());
            None
        }
    }
}

#[test]
fn candidate_five_engine_exist_and_has_measure() {
    let Some(bank) = bank() else {
        eprintln!("[skip] no game installation");
        return;
    };
    assert_eq!(bank.waves().len(), 50, "the .sam should hold 50 WAVEs");

    let mut total_samples = 0usize;
    for &i in CANDIDATE_ENGINE {
        let engine = Engine::from_bank(&bank, i, ENGINE_CUT)
            .unwrap_or_else(|| panic!("candidate {i} should exist in the .sam"));
        assert!(!engine.samples.is_empty(), "sample {i} is empty");
        assert!(
            engine.origin_rate >= 11_025,
            "odd sample rate for {i}: {}",
            engine.origin_rate
        );
        assert!(engine.repeat, "{i} should loop (DLL table)");
        assert!(engine.use_adjustment, "{i} should take the delta adjustment");
        assert_eq!(engine.reference_distance, 5_720.0);
        let seconds = engine.samples.len() as f64 / engine.origin_rate as f64;
        assert!(seconds > 0.2, "{i} only lasts {seconds:.3} s");
        total_samples += engine.samples.len();
        eprintln!(
            "NOTE: sample {i}: {} samples at {} Hz = {:.3} s (loops={})",
            engine.samples.len(),
            engine.origin_rate,
            seconds,
            engine.repeat
        );
    }
    println!("NOTE: the 5 candidates add up to {total_samples} samples");
}

#[test]
fn real_bank_mixed_engine_exits_with_size_and_sign_and_does_not_finish() {
    let Some(bank) = bank() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let format = Format::new(22_050, 1);
    let engine = Engine::from_bank(&bank, audio::ENGINE_PER_DEFAULT, ENGINE_CUT)
        .expect("the default engine sample");
    let mut scene = Scene::with_engine(format, engine);
    scene.set_regime(ENGINE_CUT / 3);

    let mut output = WavOutput::new(format);
    let total = scene.play(&mut output, format.rate as usize / 4, 10);
    assert_eq!(total, format.rate as usize / 4 * 10);
    assert_eq!(output.len(), total);
    assert!(output.rms() > 100.0, "the engine is nearly silent: RMS {}", output.rms());
    assert!(output.peak() > 1_000, "the engine is nearly silent: peak {}", output.peak());

    let last = &output.samples()[output.len() - 1_000..];
    let rms_end: f64 = (last.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / 1_000.0).sqrt();
    assert!(rms_end > 100.0, "the end of the sound went silent: RMS {rms_end}");
    eprintln!(
        "NOTE: real engine, {} samples: peak {}, RMS {:.0}, RMS at the end {:.0}",
        output.len(),
        output.peak(),
        output.rms(),
        rms_end
    );
}

#[test]
fn lap_real_engine_loop_many_times_without_holes() {
    let Some(bank) = bank() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let format = Format::new(22_050, 1);
    let engine = Engine::from_bank(&bank, 34, ENGINE_CUT).expect("o fall_2");
    let duration = engine.samples.len();
    let natural_rate = engine.origin_rate;
    let mut scene = Scene::with_engine(format, engine);
    scene.set_regime(0);

    let mut output = WavOutput::new(format);
    let blocks = (format.rate as usize * 8) / (format.rate as usize / 4) + 1;
    scene.play(&mut output, format.rate as usize / 4, blocks);
    let this_step = natural_rate as f64 / format.rate as f64;
    let laps = output.len() as f64 * this_step / duration as f64;
    assert!(laps >= 2.0, "the loop should have wrapped at least twice: {laps:.2}");
    let zeros = output.samples().iter().filter(|s| **s == 0).count();
    assert!(
        zeros * 100 < output.len(),
        "too much silence in the loop: {zeros} zeros in {}",
        output.len()
    );
    assert!(!scene.engine.as_ref().unwrap().finished);
    eprintln!(
        "NOTE: fall_2 = {duration} samples at {natural_rate} Hz; mixed {} frames (the loop wrapped {laps:.2}×) with {zeros} zeros",
        output.len()
    );
}

#[test]
fn pitch_goes_up_with_regime_in_real_material() {
    let Some(bank) = bank() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let format = Format::new(22_050, 1);
    let mut consumed = Vec::new();
    for &regime in &[ENGINE_CUT / 4, ENGINE_CUT] {
        let engine = Engine::from_bank(&bank, audio::ENGINE_PER_DEFAULT, ENGINE_CUT)
            .expect("the engine sample");
        let mut scene = Scene::with_engine(format, engine);
        scene.set_regime(regime);
        let hz = scene
            .engine
            .as_ref()
            .unwrap()
            .frequency(1.0, 0);
        scene.block(format.rate as usize / 2);
        let cursor = scene.engine.as_ref().unwrap().cursor;
        consumed.push((regime, hz, cursor));
    }
    let (r1, hz1, c1) = consumed[0];
    let (r2, hz2, c2) = consumed[1];
    assert!(hz2 > hz1, "the pitch did not rise: {hz1} Hz (rpm {r1}) vs {hz2} Hz (rpm {r2})");
    assert!(hz1 > 0 && hz2 > 0, "the pitch cannot be \"unchanged\" here");
    assert!(
        c2 > c1 * 1.5,
        "the cursor did not move faster at high rpm: {c1} vs {c2}"
    );
    eprintln!("NOTE: rpm {r1} → {hz1} Hz (cursor {c1:.0}); rpm {r2} → {hz2} Hz (cursor {c2:.0})");
}

#[test]
fn real_commentary_order_one_index_line_and_reads_cav() {
    let Some(root) = root() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let Some(mut commentary) = Commentary::open(&root) else {
        eprintln!("[skip] no Comment.dat");
        return;
    };
    let index = commentary.index();
    assert_eq!(index.blocks().len(), 194, "Comment.dat should have 194 blocks");
    assert_eq!(index.language_lines(0), 279, "language 0 (English) has 279 lines");

    let line = index
        .search(0, "a01.cav")
        .expect("a01.cav should be in the index of language 0")
        .clone();
    let file = commentary.folder().join(&line.name);
    let metadata = std::fs::metadata(&file).expect("a01.cav should exist in the installation");
    assert_eq!(
        metadata.len() as u32,
        line.size,
        "the index size does not match the file on disk"
    );

    assert!(commentary.order("a01.cav"));
    assert_eq!(commentary.queued(), 1);
    let voice = commentary.next().expect("the line should leave the queue");
    assert!(voice.in_heard, "commentary is not positional");
    assert_eq!(voice.origin_rate, 22_050);
    assert_eq!(voice.samples.len(), metadata.len() as usize / 2);
    assert_eq!(commentary.queued(), 0);

    assert!(!commentary.order("this-name-does-not-exist.cav"));
    assert_eq!(commentary.queued(), 0);

    let format = Format::new(22_050, 1);
    let mut scene = Scene::new(format);
    scene.listener = audio::camera_listener([9_999.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
    scene.join(voice);
    let block = scene.block(format.rate as usize / 2);
    assert_eq!(block.len(), format.rate as usize / 2);
    assert!(block.iter().any(|s| *s != 0), "the line came out silent");
    eprintln!(
        "NOTE: a01.cav = {} bytes ({}): the line gave {} samples at 22050 Hz",
        line.size,
        file.display(),
        line.size / 2
    );
}

#[test]
fn audio_race_comment_real_dat_and_same_that_commentary_opens() {
    let Some(root) = root() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let folder = lm24_core::game_dir::data_dir(&root).join("Commentary");
    let read = CommentIndex::open(folder.join("Comment.dat"));
    let Ok(index) = read else {
        eprintln!("[skip] no Comment.dat");
        return;
    };
    let commentary = Commentary::open(&root).expect("commentary should open with the same file");
    assert_eq!(commentary.index().blocks(), index.blocks());
    assert_eq!(
        commentary.folder(),
        folder.join("english"),
        "language 0 reads its lines from english (the original's text at 0x1000e25c, lower case: FUN_10001c30)"
    );
    assert_eq!(audio_race::LANGUAGES, 6);
}
