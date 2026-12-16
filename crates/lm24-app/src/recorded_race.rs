//! Saving and resuming the 24 Hours in the pits (`<name>.lma` in Amateur, `<name>.lmp` in
//! Professional).
//!
//! - Saves: *SAVE GAME* of the pit menu (page 5) → `FUN_0042cbb0`: the `0x1b8` header and the state
//!   (`FUN_0042d0d0`). Only in the 24 Hours, stopped in the pit box with nothing left to do.
//! - Resumes: *Load … Le Mans* of screen 28 (`FUN_1003eb20`) reads the header and sets
//!   `+0x209dc = 10`; the race is built and then receives the stored state.

use std::path::{Path, PathBuf};

use bevy::prelude::Resource;
use lm24_data::car_sim::CarState;
use lm24_data::saves_and_replays::{LMP_CAR_BLOCK_SIZE, LMP_HEADER_SIZE, LMP_PLAYER_EXTRA_SIZE};
use lm24_engine::pits::Stop;

use crate::race::{CarAi, Race};
use crate::engine_screens::ScreenState;
use crate::frame_link::FrameBinding;
use crate::laps::Laps;

/// The 18 session fields.
const SESSION_SIZE: usize = 57;
/// The `+0x1c += 200` of each car when saving (`FUN_0042d0d0`): the resume drops them slightly
/// above the ground.
const CLIMB_TO_SAVE: i32 = 200;
/// `DAT_006c1a74` when resuming (the end of `FUN_004235d0`).
pub const COUNT_TO_RESUME: i32 = -0x5a;
/// `DAT_006c15c8` after saving (`0x42cdcb`).
pub const SAVED_NOTICE: i32 = 0x3c;

/// What the 24 Hours race needs to be saved and, if it came from *Load*, to be resumed.
#[derive(Resource, Clone)]
pub struct RecordableRace {
    /// The header (`0x6c77d0`): [`lm24_engine::frontend::Game::race_header`].
    pub header: [u8; LMP_HEADER_SIZE],
    /// `..\data\save\<name>.lma`/`.lmp`, in the profile folder.
    pub path: PathBuf,
    /// The file to resume (*Load* of screen 28).
    pub resume: Option<Vec<u8>>,
}

/// `ReadWriteBlock` (`0x42d0a0`): the same list of fields is used for reading and writing.
struct Flow<'a> {
    read: Option<&'a [u8]>,
    pos: usize,
    written: Vec<u8>,
}

impl Flow<'_> {
    fn bytes<const N: usize>(&mut self, v: [u8; N]) -> [u8; N] {
        match self.read {
            Some(d) => {
                let mut r = [0; N];
                r.copy_from_slice(&d[self.pos..self.pos + N]);
                self.pos += N;
                r
            }
            None => {
                self.written.extend(v);
                v
            }
        }
    }

    fn i32(&mut self, v: &mut i32) {
        *v = i32::from_le_bytes(self.bytes(v.to_le_bytes()));
    }

    fn i16(&mut self, v: &mut i16) {
        *v = i16::from_le_bytes(self.bytes(v.to_le_bytes()));
    }

    fn bool(&mut self, v: &mut bool) {
        *v = self.bytes([u8::from(*v)])[0] != 0;
    }

    fn reading(&self) -> bool {
        self.read.is_some()
    }
}

/// What a car stores outside [`CarState`], [`Laps`] and [`Stop`].
struct Rest<'a> {
    c2094: &'a mut i32,
    c2090: &'a mut i32,
    box_1ea4: &'a mut i32,
    position_2558: &'a mut i32,
    /// The blocks `+0x26e8/2708/2728/2748`.
    tires: &'a mut [[i32; 8]; 4],
}

/// The block of one car.
fn car(f: &mut Flow, car: &mut CarState, v: &mut Laps, p: &mut Stop, r: Rest) {
    if !f.reading() {
        car.pos[1] += CLIMB_TO_SAVE;
        car.far |= car.quit;
    }
    let mut bits = v.progress.state_bits as i32;
    f.i32(&mut bits);
    v.progress.state_bits = bits as u32;
    f.i32(r.c2094);
    f.i32(r.c2090);
    // `+0x1e98`: only read by the glow of `FUN_00411020`; `0x1000` from `ResetAllVars`
    // (`0x420ddc`).
    f.i32(&mut 0x1000);
    f.bool(&mut car.finished);
    f.bool(&mut car.far);
    f.bool(&mut car.quit);
    f.i32(&mut car.brake_heat);
    f.i32(r.box_1ea4);
    f.i32(&mut p.wait);
    // `+0x2180`: `[7]` of the tyre blocks has the same type.
    f.i32(&mut r.tires[0][7].clone());
    f.i32(&mut p.stopped);
    f.i32(&mut v.progress.sim.lap);
    f.i32(&mut v.progress.lap_started);
    f.i32(&mut v.progress.lap_base);
    f.i32(&mut v.clock_2540);
    for t in &mut car.gear_lap_counters {
        f.i32(t);
    }
    f.i32(&mut v.progress.sim.lap_distance);
    f.i32(&mut v.progress.sim.total_distance);
    f.i32(r.position_2558);
    f.i32(&mut car.node);
    for x in &mut car.pos {
        f.i32(x);
    }
    for m in &mut car.orient {
        f.i16(m);
    }
    // The rest of the `0x24` bytes (`+0xb6..+0xc7`) is not in `CarState`.
    f.bytes([0; 18]);
    f.i32(&mut car.recovery_timer);
    f.i32(&mut car.resched_timer);
    f.bool(&mut car.recovery);
    f.bool(&mut car.recovery_done);
    f.i32(&mut p.this_step);
    f.i32(&mut p.heading);
    f.bool(&mut p.closed_menu);
    f.i32(&mut p.time);
    // `+0x26e8`, `+0x2728`, `+0x2708`, `+0x2748`: from each, `+0xc..+0x1c`.
    for i in [0, 2, 1, 3] {
        for k in 3..8 {
            f.i32(&mut r.tires[i][k]);
        }
    }
    if f.reading() {
        rewrite_copies(car, v);
    }
}

/// The rewrite's copies of the fields read, and its own counters that the original does not have.
fn rewrite_copies(car: &mut CarState, v: &mut Laps) {
    let p = &mut v.progress;
    car.prev_pos = car.pos;
    car.previous_orient = car.orient;
    car.lap_distance = p.sim.lap_distance;
    car.total_distance = p.sim.total_distance;
    car.field_253c = p.lap_started;
    p.sector_time = car.gear_lap_counters;
    p.sim.node = car.node;
    p.prev_node = car.node;
    p.update_lap_time();
    v.counted_laps = p.lap_started.max(0) as u32;
    v.counted_steps = p.lap_time.max(0) as u64;
    car.lap = v.lap();
}

/// The whole `FUN_0042d0d0`, both ways.
fn state(f: &mut Flow, c: &mut Race, fl: &mut FrameBinding, screen: &mut ScreenState) {
    f.i32(&mut c.collision_step);
    f.i32(&mut fl.frames);
    f.i32(&mut screen.window_4bd980);
    weather(f, fl);
    f.i32(&mut c.player.dat_6c1ab0);
    f.i32(&mut c.player.dat_706264);
    f.i32(&mut c.session.dat_6c1a94);
    f.i32(&mut c.session.dat_6c1a9c);
    f.i32(&mut c.withdrawals_4bd960);
    f.i32(&mut c.withdrawals_4bd3ec);
    let n = c.n_in_table();
    let order = &mut c.order_in_track;
    if order.list_4bc658.len() != n {
        order.list_4bc658 = (0..n).collect();
        order.index_544 = vec![0; n];
        order.interval_4bc718 = vec![0; n];
    }
    for k in &mut order.list_4bc658 {
        let mut i = *k as i32;
        f.i32(&mut i);
        *k = (i.max(0) as usize).min(n - 1);
    }
    for i in 0..n {
        let mut position = c.standings.position_2558.get(i).copied().unwrap_or(0);
        match c.table_car(i) {
            Some(k) if k >= 1 => opponent(f, &mut c.ai[k - 1], &mut position),
            _ => player(f, c, &mut position),
        }
        if let Some(p) = c.standings.position_2558.get_mut(i) {
            *p = position;
        }
    }
    // `body+0x1cc` (only ever written as 0 in what was read) and the 12 zones `body+0x1fc`.
    f.bytes([0; LMP_PLAYER_EXTRA_SIZE]);
    for z in &mut c.player.car.damage_zones {
        f.i32(z);
    }
}

/// `0xa281bc..0x6fe1de`: the current weather condition, the next one and what is derived from them.
fn weather(f: &mut Flow, fl: &mut FrameBinding) {
    let k = &mut fl.weather;
    let mut current = k.current as i32;
    let mut next = k.next.map_or(current, |s| s as i32);
    f.i32(&mut current);
    f.i32(&mut next);
    let a = k.conditions.get(k.current).cloned();
    let s = k
        .next
        .and_then(|s| k.conditions.get(s).cloned())
        .or_else(|| a.clone());
    let (mut density, mut color, mut flags) = (0, [0i16; 3], [false; 3]);
    if let (Some(a), Some(s)) = (a, s) {
        density = s.density - a.density;
        if a.fog && s.fog {
            color = [0, 1, 2].map(|i| i16::from(s.color[i]) - i16::from(a.color[i]));
        }
        flags = [a.rain, a.fog, a.lightning];
    }
    f.i32(&mut density);
    for x in &mut color {
        f.i16(x);
    }
    for b in &mut flags {
        f.bool(b);
    }
    if f.reading() {
        let n = k.conditions.len();
        let fit = |i: i32| usize::try_from(i).ok().filter(|i| *i < n);
        if let (Some(a), Some(s)) = (fit(current), fit(next)) {
            (k.current, k.next) = (a, Some(s));
        }
    }
}

fn opponent(f: &mut Flow, c: &mut CarAi, position: &mut i32) {
    let mut tires = c.body.as_ref().map_or([[0; 8]; 4], |k| k.tires);
    let (mut c2094, mut c2090) = (c.car.engine_temp, c.car.fuel);
    car(
        f,
        &mut c.car,
        &mut c.laps,
        &mut c.ai.stop,
        Rest {
            c2094: &mut c2094,
            c2090: &mut c2090,
            box_1ea4: &mut c.ai.box_1ea4,
            position_2558: position,
            tires: &mut tires,
        },
    );
    if f.reading() {
        (c.car.engine_temp, c.car.fuel) = (c2094, c2090);
        c.ai.bits_1ea0 = c.laps.progress.state_bits;
        c.car.wheel_height = tires.map(|b| b[6]);
        if let Some(k) = c.body.as_mut() {
            (k.tires, k.c_2090) = (tires, c2090);
        }
    }
}

fn player(f: &mut Flow, c: &mut Race, position: &mut i32) {
    // In the pit box the AI drives: `+0x1ea4..1ec4` lives in the driver.
    let mut driver = match c.player_driver.take().filter(|_| !f.reading()) {
        Some(k) => k,
        None => Box::new(c.player_new_driver()),
    };
    let j = &mut c.player;
    let mut tires = j.tires.unwrap_or_else(|| {
        lm24_data::wheel_car_tire::new_tires(i32::from(j.race_options.tyres))
    });
    car(
        f,
        &mut j.car,
        &mut j.laps,
        &mut driver.ai.stop,
        Rest {
            c2094: &mut j.c2094,
            c2090: &mut j.c2090,
            box_1ea4: &mut driver.ai.box_1ea4,
            position_2558: position,
            tires: &mut tires,
        },
    );
    if !f.reading() {
        (driver.car.pos, driver.car.far) = (j.car.pos, j.car.far);
        c.player_driver = Some(driver);
        return;
    }
    j.tires = Some(tires);
    j.car.wheel_height = tires.map(|b| b[6]);
    j.car.fuel = j.c2090;
    // The driver's body comes from the player: rebuilt with the tyres and fuel read.
    let mut new = Box::new(c.player_new_driver());
    new.ai.stop = driver.ai.stop;
    new.ai.box_1ea4 = driver.ai.box_1ea4;
    new.ai.bits_1ea0 = c.player.laps.progress.state_bits;
    new.car.node = c.player.car.node;
    if let Some(k) = new.body.as_mut() {
        k.tires = tires;
    }
    c.player_driver = Some(new);
}

/// `FUN_0042cbb0`: the bytes of the file.
pub fn serialize(
    header: &[u8; LMP_HEADER_SIZE],
    c: &mut Race,
    fl: &mut FrameBinding,
    screen: &mut ScreenState,
) -> Vec<u8> {
    let mut f = Flow {
        read: None,
        pos: 0,
        written: header.to_vec(),
    };
    state(&mut f, c, fl, screen);
    f.written
}

/// Writes `data` to `path` (`_lcreat`/`_lwrite`).
pub fn save_in(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(path, data)
}

/// The end of `FUN_004235d0` with `DAT_006ea990 == 10` (`0x4242a2..`), on the race already built.
pub fn resume(
    data: &[u8],
    c: &mut Race,
    fl: &mut FrameBinding,
    screen: &mut ScreenState,
) -> Result<(), String> {
    let n = c.n_in_table();
    let in_file = data
        .get(0xc..0x10)
        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let precise = LMP_HEADER_SIZE
        + SESSION_SIZE
        + n * (4 + LMP_CAR_BLOCK_SIZE)
        + 2 * LMP_PLAYER_EXTRA_SIZE;
    if n == 0 || in_file != n || data.len() != precise {
        return Err(format!(
            "{} bytes and {in_file} cars; the race has {n} ({precise} bytes)",
            data.len()
        ));
    }
    c.player.race_options.pits_on = true;
    c.dat_6c15c4 = false;
    c.ai_drives_player = false;
    c.dat_4bcc30 = 0;
    c.release_start();
    c.player.count = COUNT_TO_RESUME;
    let mut f = Flow {
        read: Some(data),
        pos: LMP_HEADER_SIZE,
        written: Vec::new(),
    };
    state(&mut f, c, fl, screen);
    let (level, value) = (c.player.dat_6c1ab0, c.player.dat_706264);
    c.player.set_severity_level(level, value);
    c.player.laps.cfg.race_time_elapsed = fl.frames;
    screen.transition_4bc80c = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::{ls_car_ids, SessionGrid, FrontendGrid};
    use crate::frame_link::FrameConfig;
    use lm24_engine::pits as bx;

    fn race_24() -> Option<Race> {
        let root = lm24_core::game_dir::root();
        let world = lm24_engine::world::World::from_install(&root, 2).ok()?;
        let g = FrontendGrid {
            session_kind: 5,
            list: vec![1, 2, 3, 4, 5, 8, 9, 10],
            order: vec![2, 10, 9, 8, 5, 4, 3, 1],
            player: 2,
            rain_20e60: None,
            laps_20e48: 3,
            race_20e44: 300_000,
            test_car_20c78: false,
            targets_20a0c: lm24_engine::frontend::START_TARGETS,
            hour_and_scale: [0xc4e0, 0, 0],
            weather_20e4c: 0,
        };
        let g = SessionGrid::from_frontend(&g, &ls_car_ids(&root))?;
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &g,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let mut o = c.player.race_options;
        (o.pits_on, o.pro) = (true, true);
        c.player.set_race_options(o);
        c.pits_in_load();
        Some(c)
    }

    fn until_stop_in_box(c: &mut Race) {
        (c.dat_6c15c4, c.ai_drives_player) = (false, false);
        c.release_start();
        c.player.count = -1000;
        for _ in 0..600 {
            c.one_step();
        }
        let p = c.path.nodes[0].line(1);
        (c.player.car.pos, c.player.car.prev_pos) = (p, p);
        c.player.laps.progress.state_bits =
            lm24_data::car_race::META_FLAG | bx::NEAR_BOX;
        for _ in 0..120 {
            c.one_step();
        }
        assert_eq!(c.player_stop().unwrap().this_step, bx::STOPPED_STEP);
    }

    #[test]
    fn the_24_hours_race_saves_if_and_resumes_if() {
        let Some(mut a) = race_24() else {
            return;
        };
        let cfg = FrameConfig::default();
        let mut fl = FrameBinding::new(cfg.clone(), Default::default());
        let mut screen = ScreenState::default();
        until_stop_in_box(&mut a);
        fl.frames = 12_345;
        a.stop_tires(3);
        a.player.tires.as_mut().unwrap()[1][3] = 0x80_0000;
        a.player.c2090 = 0x70_0000;
        a.player.car.damage_zones[9] = 33;
        a.player.laps.progress.lap_started = 4;
        a.player.car.gear_lap_counters = [900, 800, 77];
        a.withdrawals_4bd3ec = 3;
        let y = a.player.car.pos[1];
        let cab = [7u8; LMP_HEADER_SIZE];
        let mut cab = cab;
        cab[0xc..0x10].copy_from_slice(&(a.n_in_table() as u32).to_le_bytes());
        let d = serialize(&cab, &mut a, &mut fl, &mut screen);
        assert_eq!(d.len(), 0x1b8 + 57 + 8 * (4 + 234) + 96);
        assert_eq!(a.player.car.pos[1], y + CLIMB_TO_SAVE);

        let s = lm24_data::saves_and_replays::Snapshot::from_bytes(d.clone()).unwrap();
        assert_eq!((s.cars().len(), s.rest().len()), (8, 96));
        let j = a.player_index_in_table;
        assert_eq!(s.cars()[j].u32_at(2), Some(0x70_0000));
        assert_eq!(s.cars()[j].u32_at(27), Some(bx::STOPPED_STEP as u32));

        let mut b = race_24().unwrap();
        let mut fl2 = FrameBinding::new(cfg, Default::default());
        let mut screen2 = ScreenState::default();
        assert!(resume(&d[..d.len() - 1], &mut b, &mut fl2, &mut screen2).is_err());
        assert!(b.dat_6c15c4, "nothing changed");
        resume(&d, &mut b, &mut fl2, &mut screen2).unwrap();
        assert!(!b.dat_6c15c4 && screen2.transition_4bc80c && fl2.frames == 12_345);
        assert_eq!(b.player.laps.lap(), a.player.laps.lap());
        assert_eq!(b.player.tire_kind(), 3);
        assert_eq!(b.player.laps.progress.lap_time, 77);
        for car in b.ai.iter_mut().map(|k| &mut k.car).chain([&mut b.player.car]) {
            car.pos[1] -= CLIMB_TO_SAVE;
        }
        assert!(serialize(&cab, &mut b, &mut fl2, &mut screen2) == d);

        let before: Vec<_> = b.ai.iter().map(|k| k.car.pos).collect();
        let box_ = b.player.car.pos;
        for _ in 0..300 {
            b.one_step();
        }
        let p = b.player.car.pos;
        println!("player {box_:?} -> {p:?}");
        assert_eq!((p[0], p[2]), (box_[0], box_[2]), "stopped in the pit box");
        assert!((p[1] - box_[1]).abs() < 64 * 400, "fell");
        for (k, (c, a)) in b.ai.iter().zip(&before).enumerate() {
            let d = [0, 2].map(|i| f64::from(c.car.pos[i] - a[i]) / 64.0 / 4096.0);
            println!("ai {k}: moved {:.1} E, no ground {}", d[0].hypot(d[1]), c.steps_without_ground);
            assert!(d[0].hypot(d[1]) > 1.0, "ai {k} does not move");
        }
        b.player_stop_mut().unwrap().closed_menu = true;
        let mut n = 0;
        while b.player_driver.is_some() {
            b.one_step();
            n += 1;
            assert!(n < 2500, "did not leave the pits");
        }
        println!("left the pits in {n} steps, lap {}", b.player.laps.lap());
        assert_eq!(b.player.laps.progress.lap_started, 4);
    }
}
