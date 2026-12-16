//! The start of the demonstration (session kind 8, attract; `frontend.dll`).
//!
//! - The counter (`FUN_1001a070` `0x1001a24e..0x1001a2ad`, after the update `FUN_1001bad0`): on
//!   screen `DAT_101f9930 == 0`, `fps = 1000 / (dt + 1)` and, if `fps > 10`,
//!   `DAT_101e28ec += 1 / fps` (`f32`). With `DAT_1024eec8 == 0` and `101e28ec >= 120` it calls
//!   `FUN_100174c0`; with `1024eec8` on it only turns it off (the first frame does not count).
//! - What resets it: `frontend_init` (`0x10019e3c`, always; the first `FUN_10019140` also sets
//!   `1024eec8 = 1`) and `FUN_1001bad0` (`0x1001bd80`): a held arrow (`1024e7a0/e704/e794/e720`),
//!   a new Enter (`1024e70c`), the mouse (not used by the menus here) or screens 1, 2, 3 and 5.
//!   Esc (`1024e714`) does **not** count.
//! - `FUN_100174c0`: the track, the grid and the rest of the session; then `frontend_exit`
//!   (`FUN_10024cf0`, branch `+0x209d8 == 8`) draws the sky.

use super::*;

/// The screens where `FUN_1001bad0` resets the counter every frame (`0x1001bdcb..`).
pub const SCREENS_THAT_ZERO_COUNTER: [u8; 4] = [1, 2, 3, 5];
/// `0x1006e0ac`: the idle seconds.
pub const STOPPED_SECONDS: f32 = 120.0;
/// `0x1006e0b0`: below this the frame does not count.
pub const FPS_MINIMUM: f32 = 10.0;
/// `0x20e50 = 0xc4e0`: 14:00.
pub const DEMO_HOUR: u32 = 0xc4e0;
/// `+0x20e44 = 99`.
pub const DEMO_E44: u32 = 99;
/// Table `local_8c[0x1f..0x23]` of `FUN_10024cf0` (the sky of tracks 6/16 in session 8).
pub const TRACKS_6_16_SKY: [u32; 4] = [0x13, 0x14, 0x1e, 0x1f];

/// What `FUN_100174c0` drew (for the log and the tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demo {
    pub track: u32,
    pub cars: Vec<u32>,
    pub weather: u32,
    pub c44: u32,
}

impl Menus {
    /// `frontend_init`: `101e28ec = 0` (`0x10019e3c`) and, the first time (`FUN_10019140`),
    /// `1024eec8 = 1`.
    pub fn zero_demo_counter(&mut self, first: bool) {
        self.stopped_101e28ec = 0.0;
        if first {
            self.skip_1024eec8 = true;
        }
    }

    /// `FUN_1001bad0` saw input in this frame (a held arrow or a new Enter).
    pub fn had_input_in_frontend(&mut self) {
        self.stopped_101e28ec = 0.0;
    }

    /// One frame of the counter, after the update. `dt_ms` is the `timeGetTime` since the previous
    /// frame. After 120 s idle on screen 0 it opens the demonstration.
    pub fn count_stopped_time(&mut self, dt_ms: u32) -> Vec<Request> {
        if SCREENS_THAT_ZERO_COUNTER.contains(&self.screen) {
            self.stopped_101e28ec = 0.0;
        }
        if self.screen != 0 || self.game.state != Door::Menus {
            return Vec::new();
        }
        let fps = 1000.0 / (dt_ms as f32 + 1.0);
        if fps > FPS_MINIMUM {
            self.stopped_101e28ec += 1.0 / fps;
        }
        if self.skip_1024eec8 {
            self.skip_1024eec8 = false;
            return Vec::new();
        }
        if self.stopped_101e28ec >= STOPPED_SECONDS {
            return self.open_demo().map(|_| vec![Request::OpenRace]).unwrap_or_default();
        }
        Vec::new()
    }

    /// `FUN_100174c0` and branch 8 of `FUN_10024cf0`. `None` (the door stays closed) only when data
    /// is missing: the grids of `lmcds.dat`, or enough teams for the 24 cars (the original looped
    /// forever or read unfilled memory).
    pub fn open_demo(&mut self) -> Option<Demo> {
        let rng = &mut self.game.attract_prng;
        // `(rand() == 0) % 7 == 0`: false only with `rand() == 0` (once in 32 768: Le Mans).
        let (track, n) = if rng.rand() != 0 {
            let track = loop {
                let p = u32::from(RECORD_TRACKS[(rng.rand() % 14) as usize]);
                if p != 10 && p != 4 {
                    break p;
                }
            };
            // The original stores a sky here that `frontend_exit` always replaces: only the `rand` matters.
            rng.rand();
            (track, 8usize)
        } else {
            (7, crate::attract_24h::GRID_CARS)
        };
        let cars: Vec<u32> = if track == 7 {
            // `thunk_FUN_10023dc0` with `DAT_1021f201` and `DAT_1024dcc4`, like the 24 Hours.
            let player =
                u32::from(self.campaign.careers[usize::from(REGION_LE_MANS)].player_team);
            let exist = self.teams_that_exist.clone();
            let exists = |id: u32| u8::try_from(id).is_ok_and(|e| exist.contains(&e));
            let s = crate::attract_24h::draw_grid_24(
                u32::from(self.campaign.stage),
                player,
                exists,
                &mut self.game.attract_prng,
            );
            let Some(s) = s else {
                println!("demonstration: not enough teams for the grid of 24");
                return None;
            };
            // `(int)(char)DAT_1024dcc6[i]`.
            s.ids[..n].iter().map(|&id| id as u8 as i8 as i32 as u32).collect()
        } else {
            let r1 = self.game.attract_prng.rand() as usize;
            let r2 = self.game.attract_prng.rand() as usize;
            // `DAT_10207c00 + (r1 % 18 + r2 % 3 + (r1 % 18) * 4) * 8`: line `5·(r1 % 18) + r2 % 3`.
            let line = (r1 % 18) * 5 + r2 % 3;
            let Some(g) = self.cup.grids.get(line) else {
                println!("demonstration: no grid {line} in lmcds.dat");
                return None;
            };
            g[..n].to_vec()
        };
        let grid = &mut self.game.grid;
        grid.cars[..n].copy_from_slice(&cars);
        // `0x1001763a..0x10017679`: the existing `+0x20d44` (from the previous session), sorted by key
        // `DAT_1006ef7c`, largest first (swaps with `key[d[i]] < key[d[j]]`, unsigned).
        let d = &mut grid.start_order[..n];
        for i in 0..n {
            for j in i..n {
                if crate::attract_24h::grid_key(d[i]) < crate::attract_24h::grid_key(d[j]) {
                    d.swap(i, j);
                }
            }
        }
        // `0x10017680..`: `+0x20c84` in ascending order (signed).
        let c = &mut grid.cars[..n];
        for i in 0..n {
            for j in i..n {
                if (c[j] as i32) < (c[i] as i32) {
                    c.swap(i, j);
                }
            }
        }
        grid.car_number = n as u32;
        let j = &mut self.game;
        j.session_kind = 8;
        j.state = Door::Race;
        j.day_hour = DEMO_HOUR;
        j.fields.e54 = 0;
        // `rand() & 0x80000003` with the sign correction: `rand()` is never negative.
        j.weather = j.attract_prng.rand() & 3;
        j.players = 0;
        j.fields.c78 = 0;
        j.fields.e44 = DEMO_E44;
        let mut track = track;
        if track == 7 {
            j.fields.e54 = 300;
            j.weather = 0;
        }
        if track == 10 {
            track = 9;
        }
        j.track_number = track;
        // `+0x20e10`, `+0x20e0c`, `+0x20e14` = 1.0 (the order of [`Game::factors`] is e0c, e18, e14, e10).
        j.factors[0] = 1.0;
        j.factors[2] = 1.0;
        j.factors[3] = 1.0;
        // `frontend_exit` (`FUN_10024cf0`, `+0x209d8 == 8`).
        let c44 = if j.fields.e54 == 0 {
            let rng = &mut j.attract_prng;
            match track {
                6 | 16 => TRACKS_6_16_SKY[(rng.rand() & 3) as usize],
                8 => loop {
                    let v = rng.rand() % 0x1d + 1;
                    if !matches!(v, 0x13 | 0x14 | 0xb) {
                        break v;
                    }
                },
                _ => loop {
                    let v = rng.rand() % 0x1f + 1;
                    if v != 0xb {
                        break v;
                    }
                },
            }
        } else {
            0
        };
        j.fields.c44 = c44;
        j.frontend_exit_sky = Some(c44);
        let done = Demo { track, cars: j.grid.cars[..n].to_vec(), weather: j.weather, c44 };
        println!("demonstration (FUN_100174c0): {done:?}, order {:?}", &j.grid.start_order[..n]);
        Some(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menus_with_grids() -> Menus {
        let mut m = Menus::default();
        m.cup.grids = (0..90u32).map(|k| [k + 8, k + 7, k + 6, k + 5, k + 4, k + 3, k + 2, k + 1]).collect();
        m
    }

    /// 120 s at 60 fps open the demonstration; a key in between restarts the count.
    #[test]
    fn to_120_stopped_seconds_opens_demo() {
        let mut m = menus_with_grids();
        m.screen = 0;
        m.zero_demo_counter(true);
        assert!(m.count_stopped_time(16).is_empty(), "the 1st frame is skipped");
        m.had_input_in_frontend();
        let mut n = 0;
        loop {
            n += 1;
            if !m.count_stopped_time(16).is_empty() {
                break;
            }
            assert!(n < 10_000);
        }
        // 1/fps = 17/1000 s: 120 / 0.017 ≈ 7059 frames (with the `f32` rounding).
        assert!((7050..7070).contains(&n), "{n}");
        assert_eq!(m.game.session_kind, 8);
        assert_eq!(m.game.state, Door::Race);
    }

    /// Below 10 fps the frame does not count, nor outside screen 0; screens 1/2/3/5 reset it.
    #[test]
    fn only_count_in_screen_0_is_above_10_fps() {
        let mut m = menus_with_grids();
        m.screen = 0;
        m.count_stopped_time(100);
        assert_eq!(m.stopped_101e28ec, 0.0);
        m.count_stopped_time(9);
        assert_eq!(m.stopped_101e28ec, 0.01);
        m.screen = 4;
        m.count_stopped_time(9);
        assert_eq!(m.stopped_101e28ec, 0.01);
        m.screen = 5;
        m.count_stopped_time(9);
        assert_eq!(m.stopped_101e28ec, 0.0);
    }

    /// `+0x20e60` is the memory of `0x6eae14`: it starts at 3 (`FUN_00450320` in `main`), the race
    /// leaves its last class there, and the demonstration, which does not write it, chooses its
    /// tyres from it (`0x100253ae..`: only 5/11/10/4 are left out).
    #[test]
    fn rain_demo_uses_tires_for_rain_left_by_previous_race() {
        let mut m = menus_with_grids();
        assert_eq!(m.game.rain_20e60, 3);
        m.game.adjustments.tires = crate::frontend::Tires::ALL[0];
        m.game.rain_race_end(0);
        m.game.attract_prng.srand(1234);
        m.open_demo().unwrap();
        assert_eq!(m.game.rain_20e60, 0);
        let a = m.game.race_tuning();
        assert_eq!(a.tires, crate::frontend::rain_tires(0, 0));
        assert_eq!(a.tires, 3, "heavy rain: Wets");
    }

    /// The demonstration: 8 cars of one grid line, sorted; kind 8, 14:00, `+0x20e44 = 99`, and a
    /// `frontend_exit` sky other than `0xb`.
    #[test]
    fn demo_writes_session_8() {
        let mut m = menus_with_grids();
        m.game.attract_prng.srand(1234);
        let d = m.open_demo().unwrap();
        assert!(RECORD_TRACKS.contains(&(d.track as u8)) && d.track != 4 && d.track != 10);
        assert_eq!(d.cars.len(), if d.track == 7 { 24 } else { 8 });
        assert!(d.cars.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!((m.game.session_kind, m.game.day_hour, m.game.fields.e44), (8, 0xc4e0, 99));
        assert_ne!(d.c44, 0xb);
        assert_eq!(m.game.grid.car_number as usize, d.cars.len());
    }

    /// The order of the `rand()` calls: an equal generator gives the same track and the same line.
    #[test]
    fn rand_exit_by_fun_100174c0_order() {
        let mut m = menus_with_grids();
        m.game.attract_prng.srand(77);
        let mut r = m.game.attract_prng;
        let d = m.open_demo().unwrap();
        assert_ne!(r.rand(), 0);
        let track = loop {
            let p = u32::from(RECORD_TRACKS[(r.rand() % 14) as usize]);
            if p != 10 && p != 4 {
                break p;
            }
        };
        assert_eq!(d.track, track);
        if track != 7 {
            let _c44 = r.rand();
            let line = (r.rand() as usize % 18) * 5 + r.rand() as usize % 3;
            let mut expected = m.cup.grids[line].to_vec();
            expected.sort();
            assert_eq!(d.cars, expected);
            assert_eq!(d.weather, r.rand() & 3);
        }
    }
}
