//! `FUN_100180c0` (frontend.dll), the preparation of screen 6 "24 h", with a fixed list of 13 ids,
//! plus the 24-car grid functions (`FUN_10023dc0`, `FUN_10024160`, `FUN_10024430`).

/// The fixed list `local_38[1..13]`.
pub const FIXED_LIST: [u32; 13] = [1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 16, 17];

/// Ids `>= 0x1f` are not copied to `+0x20d44`.
pub const ID_LIMIT: u32 = 0x1f;

/// Slot skipped in the copy to `+0x20d44`.
pub const SKIPPED_SLOT: usize = 6;

/// The fields written (name = offset in the player block).
#[derive(Debug, Clone, PartialEq)]
pub struct Bloco24hList {
    pub e1c: u32,
    pub e209dc: u32,
    pub e209d8: u32,
    pub e20c78: u32,
    pub e20c74: u32,
    /// `+0x20c80` = 13.
    pub e20c80: u32,
    /// `+0x20c44` = 8, 9 or 10.
    pub e20c44: u32,
    /// `+0x20ce0`: the player's id, if not in the list.
    pub e20ce0: Option<u32>,
    /// `+0x20d5c` = `+0x20e04`.
    pub e20d5c: u32,
    /// `+0x20d44 + slot*4` (slots 0..5 and 7+; 6 is left unwritten = `None`).
    pub e20d44: Vec<Option<u32>>,
    pub e20e04: u32,
    pub e20e08: u32,
    pub e20e44: u32,
    pub e20e54: u32,
    pub e20e5c: u32,
    pub e20e64: u32,
    pub e20e68: f32,
    pub e20e6c: u32,
    pub e20e78: u32,
    pub e20e0c: f32,
    pub e20e10: f32,
    pub e20e14: f32,
    pub e20e18: f32,
}

/// `(FUN_1005de21() & 0x80000001, sign corrected) + 9`: the C remainder of `rand % 2`, plus 9.
pub fn rand_c44(rand: i32) -> u32 {
    (rand % 2 + 9) as u32
}

/// Runs the function. `id_player` = `+0x20e04`; `rand` = the result of `FUN_1005de21`.
pub fn prepare_24h(id_player: u32, rand: i32) -> Bloco24hList {
    let in_list = FIXED_LIST.contains(&id_player);
    let mut e20d44 = Vec::new();
    for &id in FIXED_LIST
        .iter()
        .filter(|&&i| i != id_player && i < ID_LIMIT)
    {
        if e20d44.len() == SKIPPED_SLOT {
            e20d44.push(None);
        }
        e20d44.push(Some(id));
    }
    Bloco24hList {
        e1c: 3,
        e209dc: 0,
        e209d8: 4,
        e20c78: 0,
        e20c74: 1,
        e20c80: 13,
        e20c44: rand_c44(rand),
        e20ce0: if in_list { None } else { Some(id_player) },
        e20d5c: id_player,
        e20d44,
        e20e04: id_player,
        e20e08: 1,
        e20e44: 3,
        e20e54: 0,
        e20e5c: 1,
        e20e64: 0,
        e20e68: f32::from_bits(0x3e99_999a),
        e20e6c: 1,
        e20e78: 1,
        e20e0c: f32::from_bits(0x3f33_3333),
        e20e10: f32::from_bits(0x3f33_3333),
        e20e14: f32::from_bits(0x3f4c_cccd),
        e20e18: 0.5,
    }
}


/// `FUN_1005de21` (`attract_rand`) / `FUN_1005de17` (`srand`): Microsoft's CRT `rand()`. State at
/// `DAT_101e0544`; `x = x*0x343fd + 0x269ec3`, returns `(x >> 16) & 0x7fff`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrtRand {
    pub state: u32,
}

impl Default for CrtRand {
    /// The CRT's default seed (`srand(1)`), until `frontend_init` seeds it with `time(0)`
    /// ([`crate::frontend::Game::seed_frontend_init`]).
    fn default() -> Self {
        Self { state: 1 }
    }
}

impl CrtRand {
    pub const fn with_seed(seed: u32) -> Self {
        Self { state: seed }
    }

    /// `FUN_1005de17`.
    pub fn srand(&mut self, seed: u32) {
        self.state = seed;
    }

    /// `FUN_1005de21`: 15 bits, `0..=0x7fff`.
    pub fn rand(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(0x343fd).wrapping_add(0x269e_c3);
        (self.state >> 16) & 0x7fff
    }
}

/// `+0x20c80` in the 24-car grid.
pub const GRID_CARS: usize = 24;

/// How many team flags `FUN_10023dc0` clears (step `0x10a`, from `0x10209c21` to `0x10210409`).
pub const CLEAN_TEAMS: usize = 100;

/// `_DAT_1024e5f4` by campaign `t = DAT_1021f201`: 0 → `0x1f`, 1 → `0x3d`, other → 1.
pub fn campaign_e5f4(t: u32) -> u32 {
    match t {
        0 => 0x1f,
        1 => 0x3d,
        _ => 1,
    }
}

/// Result of [`draw_grid_24`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draw24 {
    /// `_DAT_1024e5f4`.
    pub e5f4: u32,
    /// `DAT_1024dcc6[0..0x18)`; the last one is the player (or 12 if the player is 0).
    pub ids: [u32; GRID_CARS],
}

/// `FUN_10023dc0`: draws the 24 ids in 3 blocks of 8.
///
/// - `t` = `DAT_1021f201`; `player` = `DAT_1024dcc4`;
/// - `exists(id)` = `DAT_10209c20[id*0x10a] != 0` (the team exists).
pub fn draw_grid_24(
    t: u32,
    player: u32,
    exists: impl Fn(u32) -> bool,
    rng: &mut CrtRand,
) -> Option<Draw24> {
    let mut flag = [false; CLEAN_TEAMS];
    let reserve = if player == 0 { 12 } else { player as usize };
    if let Some(f) = flag.get_mut(reserve) {
        *f = true;
    }
    let mut ids = [0u32; GRID_CARS];
    let mut cand: u32 = 0;
    // (first slot, block base, rejects 0x2c)
    for (start, base, reject_2c) in [(0usize, 1u32, false), (8, 0x3d, false), (16, 0x1f, true)] {
        for slot in start..start + 8 {
            let mut attempts = 0u32;
            loop {
                let c = cand as usize;
                let ok =
                    c < CLEAN_TEAMS && exists(cand) && !flag[c] && !(reject_2c && cand == 0x2c);
                if ok {
                    break;
                }
                attempts += 1;
                if attempts > 100_000 {
                    return None;
                }
                cand = rng.rand() % 0x1e + base;
            }
            ids[slot] = cand;
            flag[cand as usize] = true;
        }
    }
    ids[GRID_CARS - 1] = if player == 0 { 12 } else { player };
    Some(Draw24 {
        e5f4: campaign_e5f4(t),
        ids,
    })
}

/// `DAT_1006ef7c`: sort key per car id (`0..0x4a`; `255` = outside).
pub const GRID_KEYS: [u8; 75] = [
    255, 7, 12, 0, 3, 10, 255, 255, 8, 4, 6, 9, 14, 5, 255, 255, 1, 2, 13, 11, // 0..19
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, // 20..30
    33, 40, 255, 28, 34, 35, 32, 38, 39, 31, 36, 30, // 31..42
    255, 255, 42, 255, 29, 37, 43, 41, // 43..50
    255, 255, 255, 255, 255, 255, 255, 255, 255, // 51..59
    20, 15, 18, 23, 21, 22, 26, 27, 25, 16, 17, 19, 255, 24, 0, // 60..74
];

/// `DAT_1006ef7c[id]`; from 75 on the binary reads 0 (not 255).
pub fn grid_key(id: u32) -> u8 {
    GRID_KEYS.get(id as usize).copied().unwrap_or(0)
}

/// What `FUN_10024160`/`FUN_10024430` leave in the grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid24 {
    /// `+0x20c84..+0x20ce0` (24 `dword`): the ids in ascending order.
    pub e20c84: [u32; GRID_CARS],
    /// `+0x20d44..+0x20da0` (24 `dword`): the starting order (index 0 starts last).
    pub e20d44: [u32; GRID_CARS],
}

/// The reversed copy of both functions (`0x100241b3..0x100241d6`): `d44[k] = c84[23 - k]`.
fn inverted_copy(ids: &[u32; GRID_CARS]) -> [u32; GRID_CARS] {
    let mut d = [0u32; GRID_CARS];
    for (k, v) in d.iter_mut().enumerate() {
        *v = ids[GRID_CARS - 1 - k];
    }
    d
}

/// The sort of `+0x20c84` (`0x10024247..0x10024278`: ascending).
fn ascending(ids: [u32; GRID_CARS]) -> [u32; GRID_CARS] {
    let mut c = ids;
    for i in 0..GRID_CARS {
        for j in i..GRID_CARS {
            if (c[j] as i32) < (c[i] as i32) {
                c.swap(i, j);
            }
        }
    }
    c
}

/// `FUN_10024160` (the 24 Hours race, type 5): the reversed copy of the 24 ids, with `d[1..24)`
/// sorted by key `DAT_1006ef7c`, largest first (`0x100241ec..0x10024227`).
pub fn race_24h_grid(ids: [u32; GRID_CARS], player: u32) -> Grid24 {
    let mut d = inverted_copy(&ids);
    sort_by_key_with_player_head(&mut d, player);
    Grid24 {
        e20c84: ascending(ids),
        e20d44: d,
    }
}

/// The common step of `FUN_10024160` and `FUN_100223f0`: `d[1..n)` by key `DAT_1006ef7c`, largest
/// first (swaps only if `key[d[j]] > key[d[i]]`, unsigned), then `d[0] = player`.
pub(crate) fn sort_by_key_with_player_head(d: &mut [u32], player: u32) {
    for i in 1..d.len() {
        for j in i..d.len() {
            if grid_key(d[j]) > grid_key(d[i]) {
                d.swap(i, j);
            }
        }
    }
    if let Some(first) = d.first_mut() {
        *first = player;
    }
}

/// `FUN_100223f0` (*Race* on screen 40, types 3/4): the grid of the round's `n = ids.len()` cars,
/// `+0x20d44[k] = +0x20c84[n-1-k]` (copied before sorting), `d[1..n)` by key, largest first.
pub fn championship_race_grid(ids: &[u32], player: u32) -> (Vec<u32>, Vec<u32>) {
    let mut d: Vec<u32> = ids.iter().rev().copied().collect();
    if d.is_empty() {
        d.push(0);
    }
    sort_by_key_with_player_head(&mut d, player);
    let mut c = ids.to_vec();
    for i in 0..c.len() {
        for j in i..c.len() {
            if (c[j] as i32) < (c[i] as i32) {
                c.swap(i, j);
            }
        }
    }
    (c, d)
}

/// `FUN_10024430` (24 Hours qualifying, type 11): the reversed copy, the ids in ascending order,
/// and the player (looked up in `+0x20d44`) swapped with `+0x20d98` (index 21).
pub fn qualifying_24h_grid(ids: [u32; GRID_CARS], player: u32) -> Option<Grid24> {
    let mut d = inverted_copy(&ids);
    let k = d.iter().position(|&v| v == player)?;
    d.swap(21, k);
    Some(Grid24 {
        e20c84: ascending(ids),
        e20d44: d,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crt_rand_with_known_sequence_seed_1() {
        let mut r = CrtRand::default();
        let v: Vec<u32> = (0..5).map(|_| r.rand()).collect();
        assert_eq!(v, [41, 18467, 6334, 26500, 19169]);
        r.srand(1);
        assert_eq!(r.rand(), 41);
        assert_eq!(r.state, 1u32.wrapping_mul(0x343fd).wrapping_add(0x269ec3));
    }

    #[test]
    fn key_and_table_measure() {
        assert_eq!(GRID_KEYS.len(), 75);
        assert_eq!(grid_key(3), 0);
        assert_eq!(grid_key(2), 12);
        assert_eq!(grid_key(49), 43);
        assert_eq!(grid_key(72), 255);
        assert_eq!(grid_key(74), 0);
        assert_eq!(grid_key(75), 0);
        assert_eq!(grid_key(90), 0);
        assert_eq!(campaign_e5f4(0), 0x1f);
        assert_eq!(campaign_e5f4(1), 0x3d);
        assert_eq!(campaign_e5f4(2), 1);
    }

    #[test]
    fn draw_has_3_single_blocks_and_player_in_end() {
        let mut rng = CrtRand::default();
        let s = draw_grid_24(1, 5, |id| (1..=0x5a).contains(&id), &mut rng).unwrap();
        assert_eq!(s.e5f4, 0x3d);
        assert_eq!(s.ids[23], 5);
        for (i, &id) in s.ids[..8].iter().enumerate() {
            assert!((1..=0x1e).contains(&id), "A[{i}]={id}");
        }
        for &id in &s.ids[8..16] {
            assert!((0x3d..=0x5a).contains(&id));
        }
        for &id in &s.ids[16..23] {
            assert!((0x1f..=0x3c).contains(&id) && id != 0x2c);
        }
        let mut u = s.ids[..23].to_vec();
        u.sort_unstable();
        u.dedup();
        assert_eq!(u.len(), 23);
        assert!(!s.ids[..23].contains(&5));
        let mut rng2 = CrtRand::default();
        assert_eq!(
            draw_grid_24(1, 5, |id| (1..=0x5a).contains(&id), &mut rng2).unwrap(),
            s
        );
    }

    #[test]
    fn first_draw_hand() {
        let mut rng = CrtRand::default();
        let s = draw_grid_24(0, 0, |id| (1..=0x5a).contains(&id), &mut rng).unwrap();
        assert_eq!(&s.ids[..3], &[18, 5, 11]);
        assert_eq!(s.e5f4, 0x1f);
        assert_eq!(s.ids[23], 12);
    }

    #[test]
    fn absent_teams_are_rejected_and_without_teams_does_not_stay_held() {
        let mut rng = CrtRand::default();
        let s = draw_grid_24(
            0,
            3,
            |id| id != 0 && id != 0x2c && id % 2 == 1 || id >= 0x3d,
            &mut rng,
        );
        if let Some(s) = s {
            for &id in &s.ids[..23] {
                assert!(id % 2 == 1 || id >= 0x3d);
            }
        }
        assert_eq!(draw_grid_24(0, 3, |_| false, &mut rng), None);
    }

    #[test]
    fn race_copy_24_grid_sorts_by_largest_first_key_and_puts_player_in_0() {
        let mut ids = [0u32; 24];
        for (i, v) in ids.iter_mut().enumerate() {
            *v = i as u32 + 1;
        }
        let g = race_24h_grid(ids, 24);
        assert_eq!(g.e20d44[0], 24);
        let keys: Vec<u8> = g.e20d44[1..].iter().map(|&i| grid_key(i)).collect();
        assert!(keys.windows(2).all(|w| w[0] >= w[1]));
        assert!(g.e20d44[1..].contains(&1));
        assert_eq!(g.e20d44[23], 3);
        assert_eq!(&g.e20d44[21..], &[17, 16, 3]);
        assert_eq!(g.e20c84, ids);
    }

    #[test]
    fn qualifying_grid_puts_player_in_21() {
        let mut ids = [0u32; 24];
        for (i, v) in ids.iter_mut().enumerate() {
            *v = i as u32 + 1;
        }
        let g = qualifying_24h_grid(ids, 24).unwrap();
        assert_eq!((g.e20d44[21], g.e20d44[0]), (24, 3));
        assert_eq!(g.e20d44[1], 23);
        assert_eq!(g.e20d44[23], 1);
        assert_eq!(qualifying_24h_grid(ids, 99), None);
    }

    #[test]
    fn raw_list_sorts_if_by_id() {
        let mut ids = [0u32; 24];
        for (i, v) in ids.iter_mut().enumerate() {
            *v = 100 - i as u32 * 3;
        }
        let g = race_24h_grid(ids, 7);
        assert!(g.e20c84.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(g.e20d44[0], 7);
    }

    #[test]
    fn c44_stays_in_8_9_10() {
        assert_eq!(rand_c44(4), 9);
        assert_eq!(rand_c44(7), 10);
        assert_eq!(rand_c44(-3), 8);
    }

    #[test]
    fn player_outside_list_goes_to_ce0() {
        let b = prepare_24h(0x14, 2);
        assert_eq!(b.e20ce0, Some(0x14));
        assert_eq!(b.e20d44.len(), 14);
        assert_eq!(b.e20d44[6], None);
        assert_eq!(b.e20d44[7], Some(FIXED_LIST[6]));
    }

    #[test]
    fn player_in_list_does_not_enter_in_copy() {
        let b = prepare_24h(5, 1);
        assert_eq!(b.e20ce0, None);
        assert!(!b.e20d44.contains(&Some(5)));
        assert_eq!(b.e20c80, 13);
        assert!((b.e20e68 - 0.3).abs() < 1e-6);
    }
}
