//! The record of the 18 stages (the markers of screen 21), read from an installed `.sav`. Does
//! nothing without a game installation.

use lm24_data::sav::SavFile;
use lm24_engine::frontend::{Championship, STAGES};

const SAVE: &str = r"C:\Infogrames Games\Le Mans 24 Hours\Data\Save\DUKE.sav";

#[test]
fn done_stages_comes_from_sav_tail_byte_0x1d() {
    let Ok(sav) = SavFile::open(SAVE) else { return };
    let c = Championship::from_sav(&sav);
    let tail = sav.tail();
    let done: Vec<usize> = (0..STAGES).filter(|&k| c.done_stages[k]).collect();
    println!("{SAVE}: stages done {done:?}");
    for k in 0..STAGES {
        let record = &tail[0x24 + k * 0x28..0x24 + (k + 1) * 0x28];
        println!("stage {k:2}: open {} done {} +0x1e {}", record[0], record[0x1d], record[0x1e]);
        assert_eq!(c.done_stages[k], record[0x1d] != 0);
        assert_eq!(c.open_stages[k], record[0] != 0);
    }
    assert_eq!((0..12).filter(|&k| tail[0x24 + k * 0x28] == 1).count(), 12);
}
