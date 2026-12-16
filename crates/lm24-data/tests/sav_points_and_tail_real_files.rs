//! The tail of the `.sav` and the order of the championship points, against the real files (read
//! only).
//!
//! The standings are NOT in points order: they are two parallel arrays indexed by the season slot
//! (`trailer + 0x0A` = 16 team ids, `trailer + 0x114` = 16 totals). The slot is the position of the
//! team in the grid drawn at the start of the season (`FUN_10021840`: draws `N-1` teams and puts
//! the player last). The screen sorts them.

use std::path::PathBuf;

use lm24_data::sav::{self, SavFile};

const TR_COUNT: usize = 0x00;
const TR_ROUND: usize = 0x04;
const TR_PLAYER_TEAM: usize = 0x08;
const TR_IDS: usize = 0x0A;
const TR_PER_ROUND: usize = 0x22;
const SLOT_STEP: usize = 10;
const TR_TOTAL: usize = 0x114;
const SLOTS: usize = sav::TR_STANDINGS_COUNT;

const OPTIONS_TAIL: [(usize, &str); 4] = [
    (0x320, "option_0 (int)"),
    (0x324, "option_1 (float)"),
    (0x328, "option_2 (int)"),
    (0x334, "option_5 (int)"),
];

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn all_saves() -> Vec<(PathBuf, SavFile)> {
    let Some(root) = game_root() else {
        return Vec::new();
    };
    let dir = root.join("Data").join("Save");
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("sav"))
        })
        .collect();
    out.sort();
    out.into_iter()
        .map(|p| {
            let sav = SavFile::open(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            (p, sav)
        })
        .collect()
}

fn u32_le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn f32_le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[test]
fn total_are_table_sum_per_round_in_each_slot() {
    let saves = all_saves();
    if saves.is_empty() {
        eprintln!("NOTE: installation or saves folder not found; test skipped.");
        return;
    }
    let mut checked_slots = 0usize;
    for (path, sav) in &saves {
        for r in 0..sav::REGION_COUNT {
            let reg = sav.region(r).expect("valid region");
            let tr = reg.trailer_raw();
            let round = tr[TR_ROUND] as usize;
            assert!(
                round <= SLOT_STEP,
                "{} region {r}: round {round} > {SLOT_STEP} (the per-round table has 10 columns)",
                path.display()
            );
            for slot in 0..SLOTS {
                let sum: u32 = (0..round)
                    .map(|this_step| u32::from(tr[TR_PER_ROUND + slot * SLOT_STEP + this_step]))
                    .sum();
                let total = u32_le(tr, TR_TOTAL + slot * 4);
                assert_eq!(
                    total,
                    sum,
                    "{} region {r} slot {slot}: total {total} != sum of the {round} round(s) {sum}",
                    path.display()
                );
                checked_slots += 1;
            }
            for slot in 0..SLOTS {
                for this_step in round..SLOT_STEP {
                    assert_eq!(
                        tr[TR_PER_ROUND + slot * SLOT_STEP + this_step],
                        0,
                        "region {r} slot {slot} future round {this_step} should be 0"
                    );
                }
            }
        }
    }
    eprintln!("NOTE: {checked_slots} slots with total == sum of the per-round table.");
}

#[test]
fn standings_ids_are_grid_with_player_in_end() {
    let saves = all_saves();
    if saves.is_empty() {
        eprintln!("NOTE: installation or saves folder not found; test skipped.");
        return;
    }
    for (path, sav) in &saves {
        for r in 0..sav::REGION_COUNT {
            let reg = sav.region(r).expect("valid region");
            let tr = reg.trailer_raw();
            let ids: Vec<u8> = (0..SLOTS).map(|i| tr[TR_IDS + i]).collect();
            let full = ids.iter().any(|&id| id != 0);
            let player = tr[TR_PLAYER_TEAM];
            if !full {
                continue;
            }
            let mut seen: Vec<u8> = ids.iter().copied().filter(|&i| i != 0).collect();
            seen.sort_unstable();
            let before = seen.len();
            seen.dedup();
            assert_eq!(
                before,
                seen.len(),
                "{} region {r}: repeated ids in the grid {ids:?}",
                path.display()
            );
            if player != 0 {
                let last = *ids.last().expect("16 slots");
                assert_eq!(
                    last, player,
                    "{} region {r}: the last id ({last}) should be the player's team ({player}); ids = {ids:?}",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn point_order_is_not_standings() {
    let saves = all_saves();
    if saves.is_empty() {
        eprintln!("NOTE: installation or saves folder not found; test skipped.");
        return;
    }
    for (path, sav) in &saves {
        for r in 0..2 {
            let reg = sav.region(r).expect("valid region");
            let tr = reg.trailer_raw();
            let round = tr[TR_ROUND] as usize;
            let ids: Vec<u8> = (0..SLOTS).map(|i| tr[TR_IDS + i]).collect();
            let total: Vec<u32> = (0..SLOTS).map(|i| u32_le(tr, TR_TOTAL + i * 4)).collect();
            if total.iter().all(|&t| t == 0) {
                continue;
            }
            for slot in 0..SLOTS {
                let column: u32 = (0..round)
                    .map(|p| u32::from(tr[TR_PER_ROUND + slot * SLOT_STEP + p]))
                    .sum();
                assert_eq!(total[slot], column, "region {r} slot {slot}");
            }
            let descending = total.windows(2).all(|w| w[0] >= w[1]);
            let ascending = total.windows(2).all(|w| w[0] <= w[1]);
            let pairs: Vec<(u8, u32)> =
                ids.iter().copied().zip(total.iter().copied()).collect();
            let mut screen = pairs.clone();
            screen.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            eprintln!(
                "NOTE: {} region {r}: round {round}; 16 totals = {total:?}; monotonic? descending={descending} ascending={ascending}",
                path.display()
            );
            eprintln!("       slots (team:points) = {pairs:?}");
            eprintln!("       screen order (by points) = {screen:?}");
            let sum: u32 = total.iter().sum();
            eprintln!("       sum of the season points = {sum}");
        }
    }
}

#[test]
fn change_0x2f4_0x34c_mirrors_lemans_ini_options() {
    let saves = all_saves();
    if saves.is_empty() {
        eprintln!("NOTE: installation or saves folder not found; test skipped.");
        return;
    }
    let ini: Option<[u32; 11]> = game_root()
        .map(|r| r.join("Bin").join("lemans.ini"))
        .filter(|p| p.is_file())
        .map(|p| std::fs::read(p).expect("lemans.ini should be readable"))
        .filter(|b| b.len() >= 0x50 + 44)
        .map(|b| {
            let mut block = [0u32; 11];
            for (i, v) in block.iter_mut().enumerate() {
                *v = u32_le(&b, 0x50 + i * 4);
            }
            block
        });

    for (path, sav) in &saves {
        let tail = sav.tail();
        for off in (0x2F4..0x320).chain(0x338..0x34C) {
            assert_eq!(
                tail[off], 0,
                "{}: tail+{off:#X} should be 0 (not part of the options block)",
                path.display()
            );
        }
        let d0 = u32_le(tail, 0x320);
        let d1 = f32_le(tail, 0x324);
        let d2 = u32_le(tail, 0x328);
        let d5 = u32_le(tail, 0x334);
        eprintln!(
            "NOTE: {}: tail+0x320={d0}  0x324={d1} (bits {:#010X})  0x328={d2}  0x334={d5}",
            path.display(),
            u32_le(tail, 0x324)
        );
        for (off, name) in OPTIONS_TAIL {
            if off == 0x324 {
                assert!(
                    d1.is_finite() && d1 > 0.0 && d1 <= 2.0,
                    "{}: {name} = {d1} outside (0, 2]",
                    path.display()
                );
            } else {
                let v = u32_le(tail, off);
                assert!(v <= 4, "{}: {name} = {v} (expected 0..=4)", path.display());
            }
        }
        if let Some(block) = ini {
            let mirror = [block[0], block[1], block[2], block[5]];
            let save = [d0, u32_le(tail, 0x324), d2, d5];
            let equal = mirror.iter().zip(save.iter()).filter(|(a, b)| a == b).count();
            eprintln!(
                "       `lemans.ini+0x50` [0],[1],[2],[5] = {mirror:?}; in the save {save:?} → {equal}/4 equal"
            );
        }
    }
}

#[test]
fn round_and_player_team_are_consistent() {
    let saves = all_saves();
    if saves.is_empty() {
        eprintln!("NOTE: installation or saves folder not found; test skipped.");
        return;
    }
    for (path, sav) in &saves {
        for r in 0..sav::REGION_COUNT {
            let reg = sav.region(r).expect("valid region");
            let tr = reg.trailer_raw();
            let round = tr[TR_ROUND];
            assert!(round <= 10, "{} region {r}: round {round}", path.display());
            let player = tr[TR_PLAYER_TEAM];
            if player != 0 {
                let ids: Vec<u8> = (0..SLOTS).map(|i| tr[TR_IDS + i]).collect();
                if ids.iter().any(|&id| id != 0) {
                    assert!(
                        ids.contains(&player),
                        "{} region {r}: the player's team {player} is outside the grid {ids:?}",
                        path.display()
                    );
                }
            }
            eprintln!(
                "NOTE: {} region {r}: round {round}, player {player}, e-mails {}",
                path.display(),
                tr[TR_COUNT]
            );
        }
    }
}
