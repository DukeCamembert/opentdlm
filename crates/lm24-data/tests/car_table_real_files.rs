//! The frontend's car table against the real `Bin\frontend.dll` (read only): the relevant part of
//! `FUN_1001c7e0` runs in the interpreter and gives the 44 cars. Without the installation the test
//! passes with a note.

use lm24_data::car_table::CarTable;
use std::path::PathBuf;

#[test]
fn table_exits_from_dll_with_44_cars() {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let dll = root.join("Bin").join("frontend.dll");
    if !dll.exists() {
        eprintln!("NOTE: no {} — test skipped", dll.display());
        return;
    }
    let t = CarTable::open(&dll).expect("the table should be readable");
    let numbers: Vec<u32> = t.cars.iter().map(|c| c.number).collect();
    // The list at `0x10093244`: 44 numbers.
    let expected: Vec<u32> = [1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 16, 17, 18, 19]
        .into_iter()
        .chain([31, 32])
        .chain(34..=42)
        .chain([45, 47, 48, 49, 50])
        .chain(61..=72)
        .chain([74])
        .collect();
    assert_eq!(numbers, expected);
    let c1 = t.car(1).unwrap();
    assert_eq!(c1.model, "Panoz Esperante GTR1");
    assert!(c1.team.starts_with("Panoz Motorsports"));
    assert_eq!((c1.speed, c1.acceleration, c1.stability, c1.braking), (3, 3, 4, 3));
    assert!(t.cars.iter().all(|c| !c.model.is_empty() && c.speed <= 5 && c.braking <= 5));
}
