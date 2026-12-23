//! The initial state of the body of an AI car: the [`CarAi`] read by `CarUpdateBodyAi`, built as
//! the original leaves it at the start.
//!
//! Sources: `FUN_00486360`, the common initialisation of the `.car` (the same as the player's; the
//! values derived for the player are reused), `FUN_00420fa0` (the per-car reset) and `FUN_00435900`
//! (the tyres and the fuel).

use crate::simulation_step::{HeightAdjustment, WheelGeometry, BASE_IS_K_PER_MODE};
use lm24_data::car_body_ai::CarAi;
use lm24_engine::sim::PlayerEngine;

/// `FUN_00435900` with `param_2 = 1` (the start), only the choice of the tyre mode `car+0x2180`.
pub fn ai_tire_mode(draw_100: i32, hour: i32, rain: i32) -> i32 {
    let threshold = if (0xa8c1..=0xe0ff).contains(&hour) {
        0x21
    } else {
        0x32
    };
    let drawn = i32::from(draw_100 < threshold);
    match rain {
        0 => 3,
        1 => 2,
        2 => 1,
        _ => drawn,
    }
}

/// The `+0x2090` at the end of `FUN_00435900` at the start.
pub fn ai_fuel(mode: i32, dat_6eac28: i32, dat_6eae10: i32) -> i32 {
    if dat_6eac28 == 1 && dat_6eae10 == 0 {
        0x0100_0000
    } else if mode == 1 {
        0x0080_0000
    } else {
        0x0100_0000
    }
}

/// The tyre type drawn in a pit stop (`FUN_00435900` with `param_2 = 0`).
pub fn tire_mode_in_stop(draw_100: i32, hour: i32, rain_706264: i32) -> i32 {
    let threshold = if (0xa8c1..=0xe0ff).contains(&hour) {
        0x21
    } else {
        0x32
    };
    let drawn = i32::from(draw_100 < threshold);
    if rain_706264 < 0xaf1 {
        if 0x5dc < rain_706264 {
            2
        } else {
            drawn
        }
    } else {
        3
    }
}

/// The AI's pit stop (`(*0x6c15d8)(car, 0)` of `CarSpinOut` at step `0x3b`, which is
/// `FUN_00435900`): fuel, tyres, damage and time.
pub fn stop_435900(
    k: &mut CarAi,
    draw_100: impl FnOnce() -> i32,
    hour: i32,
    rain_706264: i32,
    pits_6eac28: i32,
    pro_6eae10: i32,
) {
    k.c_209c = k.c_20e0;
    let v = [k.tires[0][3], k.tires[1][3], k.tires[2][3], k.tires[3][3]];
    let mut g = v[1];
    if v[0] <= v[1] {
        g = v[0];
    }
    if v[2] < g {
        g = v[2];
    }
    if v[3] < g {
        g = v[3];
    }
    let new = g >> 0xc < 0xc00;
    if new {
        let mode = tire_mode_in_stop(draw_100(), hour, rain_706264);
        let (base, spring) = base_is_mode_k(mode);
        (k.c_26ec, k.c_26f0, k.c_272c, k.c_2730) = (base, spring, base, spring);
        k.tires = lm24_data::wheel_car_tire::new_tires(mode);
    }
    let sum = k.tires[1][3]
        .wrapping_add(k.tires[0][3])
        .wrapping_add(k.tires[2][3])
        .wrapping_add(k.tires[3][3]);
    if pits_6eac28 == 1 && pro_6eae10 == 0 {
        k.c_2090 = 0x0100_0000;
    } else {
        let target = match (k.tires[0][7] == 1, new) {
            (true, true) => 0x0080_0000,
            (true, false) => sum >> 3,
            (false, true) => 0x0100_0000,
            (false, false) => sum >> 2,
        };
        if k.c_2090 < target {
            k.c_2090 = target;
        }
    }
}

/// What the `.car` already gave (the same sources as the player).
pub struct AiBodySources<'a> {
    /// The 27 fields of the `.car` (already clamped to the limits `0xa227d0/d4`).
    pub fields: &'a [i32; 27],
    pub engine: &'a PlayerEngine,
    pub geometry: &'a WheelGeometry,
    pub adjustment: Option<&'a HeightAdjustment>,
}

/// The initial [`CarAi`] of an opponent with the tyres `mode` (from [`ai_tire_mode`]).
pub fn start_car_ai(f: &AiBodySources, mode: i32, fuel: i32) -> CarAi {
    let k = f.fields;
    let (base, spring) = base_is_mode_k(mode);
    let mut c_211c = [0i32; 8];
    c_211c[1..].copy_from_slice(&f.engine.relations);
    CarAi {
        c_08: k[11] >> 6,
        c_2090: fuel,
        c_209c: f.engine.rpm_max,
        c_20c0: 0,
        c_20d0: f.engine.perimeter,
        c_20d4: (k[13] >> 12) + (2 - k[6]) * 2,
        c_20dc: lm24_data::car_fields::power(k[12]),
        c_20e0: f.engine.rpm_max,
        c_20e4: f.engine.rpm_peak,
        c_20e8: f.engine.rpm_min_pass,
        c_20fc: f.geometry.car_20fc,
        c_2100: f.geometry.car_2100,
        c_2114: k[6] * 0x32 + k[7],
        c_211c,
        c_2154: 1,
        c_2190: 0,
        c_2194: 0x28f,
        table_21d0: f.adjustment.map_or_else(Default::default, |a| a.table),
        c_2504: k[8],
        c_2508: 0x1000,
        c_26ec: base,
        c_26f0: spring,
        c_272c: base,
        c_2730: spring,
        tires: lm24_data::wheel_car_tire::new_tires(mode),
        // `FUN_00421470`: `+0x25e8..0x25f4 = 0x7fff`, `+0x251b = 1`, `+0x2520 = 1`.
        c_25e8_25ec_25f0_25f4: [0x7fff; 4],
        c_251b: 1,
        c_2520: 1,
        ..Default::default()
    }
}

/// `FUN_0042d6d0(car, mode)`: the base and the `k` of the wheels (`BASE_IS_K_PER_MODE`).
fn base_is_mode_k(mode: i32) -> (i32, i32) {
    usize::try_from(mode)
        .ok()
        .and_then(|m| BASE_IS_K_PER_MODE.get(m).copied())
        .unwrap_or((0, 0))
}

/// The time and rain class with which the AI body was enabled: used by the restart and by the later
/// tyre draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TireWeather {
    /// `DAT_007062e0`.
    pub hour: i32,
    /// `DAT_006eae14`; `None` without a `.coN` index (the tyres stay at field 10).
    pub rain: Option<i32>,
}

/// The `+0x2180` of a draw of `FUN_00435900(car, 1)`; without the rain class, field 10.
fn draw_mode(race: &mut crate::race::Race, weather: TireWeather, field10: i32) -> i32 {
    use lm24_engine::particles::Random;
    match weather.rain {
        Some(k) => ai_tire_mode(race.smoke.rng.rand_module(100), weather.hour, k),
        None => field10,
    }
}

/// Enables the AI body in the AI cars (always, in `Race::from_world`): each opponent gets its
/// [`CarAi`].
pub fn turn_on(race: &mut crate::race::Race, hour: i32, rain: Option<i32>) -> usize {
    let weather = TireWeather { hour, rain };
    let n = mount(race, weather);
    if n > 0 {
        race.ai_tire_weather = Some(weather);
        println!("AI body enabled in {n} car(s)");
    }
    n
}

/// The `FUN_00421470` of the repositioner on a car driven by `AiDrive` (an opponent, or the player
/// in the pit lane).
pub fn restore_by_repositioner(
    c: &mut crate::race::CarAi,
    pos: [i32; 3],
    orient: [i16; 9],
    is_player: bool,
) {
    crate::repositioner::restore_state_421470(&mut c.car, pos, orient);
    // `+0x26e4 = DAT_006eae38` (`0x421495..0x4214a2`).
    c.view_26e4 = crate::simulation::KEPT_VIEW_6EAE38.load(std::sync::atomic::Ordering::Relaxed);
    // `+0x1ea0 = 0`, `+0x1ea4`.
    c.ai.bits_1ea0 = 0;
    c.ai.pits_lane = false;
    c.laps.progress.state_bits = 0;
    c.ai.box_1ea4 = if is_player { 0 } else { -2 };
    // `+0x26b0..26bc`, `+0x26c4..26d0`, `+0x26d4`, `+0x24f4`.
    c.ai.target = 0;
    c.ai.line = 0;
    c.ai.previous_line = 0;
    c.ai.dive = 0;
    c.ai.resource_speed = 0;
    c.ai.steps_since_stop = 0;
    c.ai.direction = 0;
    // `+0x2670 = 0`, `+0x2671 = 1`, `+0x2672 = 1`, `+0x2674 = 0`.
    c.ai.lost_line = false;
    c.ai.computed_target = true;
    c.ai.returned_line = true;
    c.ai.misalignment = 0;
    // `+0x24f8`, `+0x2500`, `+0x2520 = 1`, `+0x2524`, `+0x25d0`, `+0x2518..251a = 0`, `+0x251b = 1`.
    c.ai.throttle = 0;
    c.ai.brake = 0;
    c.ai.gear = 1;
    c.ai.regime = 0;
    c.ai.gear_timer = 0;
    c.ai.start = false;
    c.ai.flag = false;
    c.ai.braking = false;
    c.ai.rodalivre = true;
    // `+0x4ac`, `+0x548`.
    c.c4ac = 0;
    c.lines_548 = 0;
    // `+0x2778..2794` (the probe caches), `+0x2798/279c` (the wall one), `+0x4b4` (the live
    // contacts).
    c.cache_probes = Default::default();
    c.body_cache = Default::default();
    c.body_probe = None;
    c.wheel_contacts = None;
    c.collision.wall_contact = None;
    c.collision.previous_collision_sides.clear();
    c.sound_engine = None;
    if let Some(k) = c.body.as_mut() {
        k.c_18 = pos[0];
        k.c_1c = pos[1];
        k.c_20 = pos[2];
        k.matrix = orient;
        k.c_30_34_38 = [0; 3];
        k.c_8c_90_94 = [0; 3];
        k.c_78 = 0;
        k.c_7c = 0;
        k.c_4ac = 0;
        k.c_4b0 = 0;
        k.c_511 = 0;
        k.c_518 = 0;
        k.c_520 = 0;
        k.c_530 = 0;
        k.c_20a0 = 0;
        k.c_20c0 = 0;
        k.c_2108 = 0;
        k.c_2190 = 0;
        k.c_24f8 = 0;
        k.c_2518 = 0;
        k.c_2519 = 0;
        k.c_251a = 0;
        k.c_251b = 1;
        k.c_2520 = 1;
        k.c_2524 = 0;
        k.c_2528 = 0;
        k.c_252c = 0;
        k.c_2560 = 0;
        k.c_2564 = 0;
        k.c_2568 = 0;
        k.c_256c = 0;
        k.c_2570 = 0;
        k.c_2574_a_2580 = [0; 4];
        k.c_2598 = 0;
        k.c_259c = 0;
        k.c_25a0 = 0;
        k.c_25a4 = 0;
        k.c_25a8 = 0;
        k.c_25b4 = 0;
        k.c_25d0 = 0;
        k.c_25d4 = 0;
        k.c_25e5 = 0;
        k.c_25e7 = false;
        k.c_25e8_25ec_25f0_25f4 = [0x7fff; 4];
        k.c_2600 = 0;
        k.c_2624_a_2627 = [0; 4];
        k.c_262c = 0;
        k.c_2630 = 0;
        k.c_26c4 = 0;
        k.c_26c8 = 0;
        k.c_26cc = 0;
        k.c_26d0 = 0;
    }
}

/// The restart (`FUN_00420940` → `FUN_004235d0` → `FUN_00420fa0` per car): builds the body again.
pub fn reconnect(race: &mut crate::race::Race) -> usize {
    match race.ai_tire_weather {
        Some(weather) => mount(race, weather),
        None => 0,
    }
}

/// The tyres of the race (`FUN_004235d0`, after the 61 settling steps; the AI tyres at `0x423f..`).
pub fn tires_after_settling(race: &mut crate::race::Race) {
    race.player.cache_probes = Default::default();
    let Some(weather) = race.ai_tire_weather else {
        return;
    };
    let Some(fields) = race.player.car_fields else {
        return;
    };
    let pits = i32::from(race.player.race_options.pits_on);
    let pro = i32::from(race.player.race_options.pro);
    for i in 0..race.ai.len() {
        if race.ai[i].body.is_none() {
            continue;
        }
        // Field 10 of the `.car` of its own model; without its parts, the player's.
        let field10 = race.ai[i]
            .pieces
            .as_ref()
            .and_then(|p| p.fields)
            .map_or(fields[10], |c| c[10]);
        let mode = draw_mode(race, weather, field10);
        let c = &mut race.ai[i];
        c.cache_probes = Default::default();
        let Some(body) = c.body.as_mut() else {
            continue;
        };
        let (base, spring) = base_is_mode_k(mode);
        (body.c_26ec, body.c_26f0, body.c_272c, body.c_2730) = (base, spring, base, spring);
        body.tires = lm24_data::wheel_car_tire::new_tires(mode);
        body.c_209c = body.c_20e0;
        body.c_2090 = ai_fuel(mode, pits, pro);
    }
}

/// The initial [`CarAi`] of each opponent, with the tyre draw of `FUN_00420fa0`.
fn mount(race: &mut crate::race::Race, weather: TireWeather) -> usize {
    let j = &race.player;
    let (Some(fields), Some(geometry)) = (j.car_fields, j.wheel_geometry) else {
        // Without a body there are no opponents.
        if !race.ai.is_empty() {
            println!(
                "AI body: without the .car or the wheel geometry the race has none of the {} opponents",
                race.ai.len()
            );
            race.ai.clear();
            race.smoke.lists.truncate(1);
        }
        return 0;
    };
    let engine = j.engine.clone();
    let adjustment = j.height_adjustment;
    if weather.rain.is_none() {
        println!(
            "AI body: no .coN index, the rain class 0x6eae14 is unknown; AI tyres = field 10 of the .car ({})",
            fields[10]
        );
    }
    let f = AiBodySources {
        fields: &fields,
        engine: &engine,
        geometry: &geometry,
        adjustment: adjustment.as_ref(),
    };
    let fields10: Vec<i32> = race
        .ai
        .iter()
        .map(|c| {
            c.pieces
                .as_ref()
                .and_then(|p| Some((p.fields?, p.geometry?)))
                .map_or(fields[10], |(k, _)| k[10])
        })
        .collect();
    let variant_modes = variant_hysteresis(race, weather, &fields10);
    let mut n = 0;
    let view = crate::simulation::KEPT_VIEW_6EAE38.load(std::sync::atomic::Ordering::Relaxed);
    for i in 0..race.ai.len() {
        // `FUN_00421470` (the setup and the restart): `+0x26e4 = DAT_006eae38`.
        race.ai[i].view_26e4 = view;
        // The sources of the opponent's own model (its `.car`, engine and geometry).
        let pieces = race.ai[i].pieces.clone();
        let own = pieces
            .as_deref()
            .and_then(|p| Some((p.fields?, p.geometry?, p)));
        let mode = match variant_modes[i] {
            Some(m) => m,
            None => draw_mode(race, weather, fields10[i]),
        };
        // `FUN_00420fa0`: `+0x2090 = 0x1000000`; `FUN_00435900` only raises it.
        let body = match &own {
            Some((c, g, p)) => start_car_ai(
                &AiBodySources {
                    fields: c,
                    engine: &p.engine,
                    geometry: g,
                    adjustment: p.adjustment.as_ref(),
                },
                mode,
                FUN_00420FA0_FUEL,
            ),
            None => start_car_ai(&f, mode, FUN_00420FA0_FUEL),
        };
        let c = &mut race.ai[i];
        c.body = Some(body);
        c.cache_probes = Default::default();
        // `FUN_00420fa0` `0x421256`: `+0x2094 = 0` (`car.engine_temp`).
        c.car.engine_temp = 0;
        c.car.far_timer = 0;
        n += 1;
    }
    n
}

/// The 1st loop of the mode variant (`FUN_004235d0` `0x423776..0x423838`): in each slot of table
/// `DAT_004bd410` with an opponent (`+0x21cc = 0xff`), `+0x21c8 = RandModulo(30) + 30`, from the
/// race `RandModulo` (`0x6f239c`), before the `FUN_00420fa0` loop of each car. The player
/// (`+0x21cc = 0`) does not draw. The variants differ in what follows in the same loop:
/// - 0 (`FUN_00425b50`) and 1 (`FUN_00427660`): also `FUN_00420fa0` (`0x425c7d`, `0x42779d`), whose
///   tyre draw is lost, because the 2nd loop repeats it;
/// - 8 (`FUN_00423450`, `0x423549`): `FUN_00420fa0` only in this loop, so the tyre draw that stays
///   is this one (returned here);
/// - 2, 3, 4, 5, 9, 10, 11 (`FUN_00427200`, `00426fa0`, `00426ad0`, `00426d20`, `00426240`,
///   `004264c0`, `004267c0`): only `+0x21c8`.
///
/// The table order is that of `ai` (the player sits in the middle without changing the order of
/// the opponents). Both the load and the restart go through here.
pub fn variant_hysteresis(
    race: &mut crate::race::Race,
    weather: TireWeather,
    fields10: &[i32],
) -> Vec<Option<i32>> {
    use lm24_engine::particles::Random;
    let kind = race.kind_raw_session;
    let mut modes = vec![None; race.ai.len()];
    race.hysteresis_21c8 = vec![0; race.ai.len()];
    for i in 0..race.ai.len() {
        race.hysteresis_21c8[i] = race.smoke.rng.rand_module(30) + 30;
        if matches!(kind, 0 | 1 | 8) {
            let m = draw_mode(race, weather, fields10[i]);
            if kind == 8 {
                modes[i] = Some(m);
            }
        }
    }
    modes
}

/// `FUN_00420fa0`: `+0x2090 = 0x1000000`.
const FUN_00420FA0_FUEL: i32 = 0x0100_0000;

/// The AI body of the player's car: in the pit lane (`+0x1ea0 & 0x40`) and in the demo the AI
/// drives it, with a [`CarAi`] built from the player's body.
pub fn player_body(j: &crate::simulation::RaceState) -> Option<CarAi> {
    let (fields, geometry) = (j.car_fields?, j.wheel_geometry?);
    let mode = j.player_body_wheels()[0].car_2180;
    let f = AiBodySources {
        fields: &fields,
        engine: &j.engine,
        geometry: &geometry,
        adjustment: j.height_adjustment.as_ref(),
    };
    let mut c = start_car_ai(&f, mode, j.c2090);
    c.c_4ac = j.car_4ac_body;
    c.c_209c = j.engine.cut;
    c.c_20a0 = u8::from(j.engine.was_cut);
    c.c_2108 = j.car_2108 as u32;
    c.c_2190 = j.engine.wheelspin;
    c.c_2524 = j.engine.rpm;
    c.c_2528 = j.engine.current;
    c.c_252c = j.engine.previous;
    c.c_2570 = j.car_2570;
    c.c_2574_a_2580 = j.wheel_forces;
    c.c_25a0 = j.car_25a0;
    c.c_25a4 = j.car_25a4;
    c.c_25a8 = j.car_25a8_body;
    c.c_25d0 = j.car_25d0;
    c.c_25e8_25ec_25f0_25f4 = j.car_25e8_25ec_25f0_25f4;
    c.c_262c = j.car_262c_previous;
    c.c_530 = j.car.drag_wear_bias;
    c.c_511 = u8::from(j.body_car_511.unwrap_or(false));
    c.c_25e7 = j.body_car_25e7.unwrap_or(false);
    c.c_2598 = j.car.car_2598;
    c.c_2630 = j.car_2630;
    c.c_263c_a_2648 = j.car.slip_263c;
    if let Some(p) = j.step_body.as_ref() {
        c.c_2624_a_2627 = p.body.car_2624_a_2627;
    }
    if let Some(p) = j.tires {
        c.tires = p;
        (c.c_26ec, c.c_26f0) = (p[0][1], p[0][2]);
        (c.c_272c, c.c_2730) = (p[2][1], p[2][2]);
    }
    Some(c)
}

/// The `car+0x26cc` left by `CarUpdateBodyPlayer`, read by `AiSenseTrack` in the AI's 1st step on
/// the player's car.
pub fn player_resource_speed(j: &crate::simulation::RaceState) -> i32 {
    j.step_body.as_ref().and_then(|p| p.body.car_26cc).unwrap_or(0)
}

/// What `CarSpinOut` (`0x42bfe0`) writes in the body in each step of the stop: speed, engine speed,
/// gear.
pub fn stop_script(
    c: &mut crate::race::CarAi,
    s: &lm24_engine::pits::StopOutput,
    progress: &lm24_data::car_race::ProgressCar,
) {
    c.car.orient = s.orient;
    c.car.vel = s.vel;
    c.car.ang_vel = [0; 3];
    c.car.state = 4;
    let base = progress.lap_base;
    let i = if progress.sim.lap < base { progress.lap_started } else { progress.sim.lap } - base;
    if let Some(n) = usize::try_from(i).ok().and_then(|i| c.car.gear_lap_counters.get_mut(i)) {
        *n += 1;
    }
    c.c4ac = s.speed_4ac;
    if let Some(body) = c.body.as_mut() {
        body.c_4ac = s.speed_4ac;
        body.c_2524 = s.rpm_2524;
        body.matrix = s.orient;
        body.c_30_34_38 = s.vel;
        body.c_8c_90_94 = [0; 3];
        body.c_2600 = 4;
        body.c_2190 = 4000;
        body.c_511 = 1;
        c.ai.regime = s.rpm_2524;
        c.sound_engine = Some((s.rpm_2524, body.c_20e0));
    }
}

/// The inverse of [`player_body`], in each step of the AI body on the player's car: what
/// `CarUpdateBodyPlayer` will read later.
pub fn return_to_player(c: &CarAi, j: &mut crate::simulation::RaceState) {
    j.car_4ac_body = c.c_4ac;
    j.engine.cut = c.c_209c;
    j.engine.was_cut = c.c_20a0 != 0;
    j.car_2108 = c.c_2108 as i32;
    j.engine.wheelspin = c.c_2190;
    j.engine.rpm = c.c_2524;
    j.engine.current = c.c_2528;
    j.engine.previous = c.c_252c;
    j.car_2570 = c.c_2570;
    j.wheel_forces = c.c_2574_a_2580;
    j.car_25a0 = c.c_25a0;
    j.car_25a4 = c.c_25a4;
    j.car_25a8_body = c.c_25a8;
    j.car_25d0 = c.c_25d0;
    j.car_25e8_25ec_25f0_25f4 = c.c_25e8_25ec_25f0_25f4;
    j.car_262c_previous = c.c_262c;
    j.car.drag_wear_bias = c.c_530;
    j.body_car_511 = Some(c.c_511 != 0);
    j.body_car_25e7 = Some(c.c_25e7);
    j.car_2630 = c.c_2630;
    if let Some(p) = j.step_body.as_mut() {
        p.body.car_2624_a_2627 = c.c_2624_a_2627;
    }
    j.tires = Some(c.tires);
}

/// The sources of the effects of the AI body (`CarUpdateBodyAi`) that live outside the car: the
/// cloud boxes, the rain and the random generator.
///
/// The generator is the race's particle generator (`RaceSmoke::rng`): the original has a single
/// stream (`DAT_006f239c`) for the body and the `Spawn*`, and each `Spawn*` runs right after the
/// draws of its point. With [`Self::spawn`] the body does the same; without it (the grid settling,
/// the opening) the points stay in `step_events` and are lit at the end of the step
/// (`consume_step_effects`).
pub struct EffectSources<'a> {
    pub regions: &'a [Vec<lm24_data::trk_nodes::Box>],
    pub smoke_point: [i32; 3],
    pub rng: &'a mut lm24_engine::particles::Generator,
    /// The race's `RandBelow` (`RaceSmoke::rand_below`, `0x6f23a0`).
    pub rand_below: &'a mut lm24_engine::ai::Draw,
    /// The race's particle lists and the model spawner (P3); `list` = that of the car of the next
    /// body (`k + 1` for `ai[k]`, `0` for the player driven by the AI).
    pub spawn: Option<SpawnInRace<'a>>,
}

/// The race's particle lists, for the AI body to light each particle at the right moment.
pub struct SpawnInRace<'a> {
    pub lists: &'a mut Vec<lm24_engine::particles::EffectList>,
    pub accumulated: &'a mut lm24_engine::particles::EmissionSummary,
    /// The parameters, the rain class and the frame (the list and the summary come from above).
    pub model: crate::race::Spawner,
    pub list: usize,
}

impl<'a> EffectSources<'a> {
    pub fn from_race(
        path: &'a crate::race::TrackPath,
        smoke: &'a mut crate::race::RaceSmoke,
    ) -> Self {
        EffectSources {
            regions: path
                .node_track
                .as_ref()
                .map_or(&[][..], |p| p.regions.as_slice()),
            smoke_point: smoke.smoke_point,
            rng: &mut smoke.rng,
            rand_below: &mut smoke.rand_below,
            spawn: None,
        }
    }

    /// Like [`Self::from_race`], with the body lighting each particle right after its point (the
    /// race step). `frame` = `DAT_006fd860`.
    pub fn from_race_spawning(
        path: &'a crate::race::TrackPath,
        smoke: &'a mut crate::race::RaceSmoke,
        frame: u32,
    ) -> Self {
        let model = crate::race::Spawner {
            list: lm24_engine::particles::EffectList::new(),
            smoke: smoke.smoke,
            spray: smoke.spray,
            clouds: smoke.clouds,
            accumulated: smoke.accumulated,
            rain_class: smoke.rain_class,
            frame,
        };
        EffectSources {
            regions: path
                .node_track
                .as_ref()
                .map_or(&[][..], |p| p.regions.as_slice()),
            smoke_point: smoke.smoke_point,
            rng: &mut smoke.rng,
            rand_below: &mut smoke.rand_below,
            spawn: Some(SpawnInRace {
                lists: &mut smoke.lists,
                accumulated: &mut smoke.accumulated,
                model,
                list: 0,
            }),
        }
    }

    /// `RaceSimulateCars` `0x47a6ca..0x47a71e`: with the regions (`DAT_006fb784 != 0`), the region
    /// bits of the car.
    pub fn outside_track(&self, c: &mut crate::race::CarAi) {
        if !self.regions.is_empty() {
            let bits = crate::car_light::region_bits(self.regions, c.car.pos.map(|v| v >> 6));
            c.regions_d8 = bits;
            c.c_21c4 = crate::simulation_step::outside_track(bits);
        }
    }
}

/// One step of the AI body (`CarUpdateBodyAi`), after `CarDynamics` (`step_only_dynamics`): copies
/// the car to the body, runs it and copies the result back.
pub fn wheel_tires(
    c: &mut crate::race::CarAi,
    g: &lm24_data::wheel_car_tire::TireGlobal,
) {
    use lm24_data::wheel_car_tire::{wheel_tire, TireInput};
    let (c2510, c2514) = (c.car.car_2510, c.car.car_2514);
    let Some(k) = c.body.as_mut() else {
        return;
    };
    for i in 0..4 {
        let e = TireInput {
            slip: k.c_263c_a_2648[i],
            material: i32::from(k.c_2624_a_2627[i] as i8),
            c262c: k.c_262c,
            c2630: k.c_2630,
            front_steered: false,
            c2510,
            flag_1ed4: false,
            c2514,
        };
        wheel_tire(&mut k.tires[i], &e, g);
    }
    (k.c_26ec, k.c_26f0) = (k.tires[0][1], k.tires[0][2]);
    (k.c_272c, k.c_2730) = (k.tires[2][1], k.tires[2][2]);
    // `car+0x2700/2720/2740/2760` = the `[6]` of the blocks (the puncture), read by the
    // `CarDynamics` of the next step.
    c.car.wheel_height = k.tires.map(|b| b[6]);
}

pub fn body_step(
    c: &mut crate::race::CarAi,
    j: &crate::simulation::RaceState,
    dat_6ea98c: i32,
    fx: &mut EffectSources,
) -> bool {
    use crate::simulation_step::WheelContact;
    use lm24_data::car_contacts_ai::{
        contacts_ai, input_speed, ContactAi, ContactInput,
    };
    use lm24_data::car_body_ai::{
        body_step_ai, EffectsAi, InputAi, ExtraAi, Material, WheelAi,
    };
    use lm24_engine::particles::Random;
    // The geometry and probes of the car's own model; without parts, the player's.
    let pieces = c.pieces.clone();
    let Some(geo) = pieces
        .as_ref()
        .and_then(|p| p.geometry)
        .or(j.wheel_geometry)
    else {
        return false;
    };
    let measure_probes = match pieces.as_ref() {
        Some(p) => p.measure_probes.as_ref(),
        None => j.measure_probes.as_ref(),
    };
    let Some(mut body) = c.body.take() else {
        return false;
    };
    // The probes (`WheelGroundContact` with the cache `car+0x2778..0x2794`), per slot `[C, D, A,
    // B]`.
    let node = c.in_world();
    let vy = if j.use_probes_measures {
        lm24_data::car_sim::world_to_local(&c.car.orient, c.car.vel)[1]
    } else {
        c.car.vel[1]
    };
    let measure = measure_probes.map(|(a, by)| (a, *by, vy));
    let segs = lm24_engine::car::probe_segments_with(
        &c.wheels,
        &node,
        &c.params,
        j.use_probes_measures,
        measure,
    );
    let mut contacts = [None; 4];
    // The raw contacts of the 4 probes, for `CarBuildPoseAi` (the shadow and the body probe).
    let mut from_ground = [None; 4];
    // The probes measured with the meshes: the original's integer points up to the contact.
    let segs_u = j.probes_u(&c.wheels, &c.car, measure_probes, vy);
    if let Some(segs) = segs_u {
        for (i, (a, b)) in segs.into_iter().enumerate() {
            let (k, new) = j.wheel_u_probe(c.cache_probes[i], a, b);
            c.cache_probes[i] = new;
            j.point_6c98c8.after_search(k.as_ref());
            from_ground[i] = k;
            contacts[i] = k.as_ref().map(WheelContact::from_ground).map(|k| ContactAi {
                point: k.point_u,
                face_6: k.normal_q12[1],
                material: k.material,
            });
        }
    } else if let Some(segs) = segs {
        // The ground around the car (a spatial index, only for speed).
        let near = j.ground_near(c.world_position(), crate::race::CAR_GROUND_RADIUS);
        for (i, (a, b)) in segs.into_iter().enumerate() {
            let (k, new) = j.wheel_probe(&near, c.cache_probes[i], a, b);
            c.cache_probes[i] = new;
            j.point_6c98c8.after_search(k.as_ref());
            from_ground[i] = k;
            contacts[i] = k.as_ref().map(WheelContact::from_ground).map(|k| ContactAi {
                point: k.point_u,
                face_6: k.normal_q12[1],
                material: k.material,
            });
        }
    }
    c.wheel_contacts = Some(from_ground);
    // `CarState` → body.
    let car = &mut c.car;
    [body.c_18, body.c_1c, body.c_20] = car.pos;
    body.c_30_34_38 = car.vel;
    body.c_8c_90_94 = car.ang_vel;
    body.matrix = car.orient;
    body.c_78 = car.engine_force;
    body.c_7c = car.lateral_torque;
    body.c_518 = car.collision_impulse[0];
    body.c_520 = car.collision_impulse[2];
    body.c_4b0 = car.field_4b0;
    body.c_24f8 = car.throttle;
    body.c_2520 = car.gear;
    // `+0x25b4` already in the game's convention: `ai::heading` is `FUN_004532b0` (`0xc00 −
    // atan2`).
    body.c_25b4 = car.steer;
    body.c_2600 = car.state;
    body.c_25d4 = car.recovery_timer;
    body.c_25e5 = u8::from(car.finished);
    body.c_2518 = u8::from(c.ai.start);
    body.c_2519 = u8::from(c.ai.flag);
    body.c_251a = u8::from(c.ai.braking);
    body.c_251b = u8::from(c.ai.rodalivre);
    body.c_25d0 = c.ai.gear_timer;
    // `+0x2524`: `AiDrive` raises/lowers the engine speed before the body; it is the same field.
    body.c_2524 = c.ai.regime;
    let r134 = geo.wheel_134.map(i32::from);
    let s = contacts_ai(&ContactInput {
        contacts,
        r134,
        matrix: &body.matrix,
        pos: [body.c_18, body.c_1c, body.c_20],
        c_262c: body.c_262c,
        c_25e8: body.c_25e8_25ec_25f0_25f4,
        center_front: geo.car_20f4.wrapping_add(geo.car_20ec),
        c_20fc: geo.car_20fc,
        center_behind: geo.car_20f8.wrapping_add(geo.car_20f0),
        c_2100: geo.car_2100,
        table: &j.material_fields,
    });
    let b = geo
        .blocks
        .unwrap_or(lm24_data::car_recenter::BlockPositions {
            x: [0; 4],
            y: [0; 4],
            z: [0; 4],
        });
    // `+0x20` of the nodes by the symmetry of `FUN_00489240` (`lateral_and_rear_wheels`).
    let x20 = [b.x[1].wrapping_neg(), b.x[1], b.x[3].wrapping_neg(), b.x[3]];
    let wheels = std::array::from_fn(|i| WheelAi {
        r20: x20[i],
        r24: s.r24[i],
        r28: b.z[i],
        r134: r134[i],
    });
    // `+0x20/24/28` of the blocks stays in the car: `CarTrackProgress` reads it next.
    c.wheel_blocks = std::array::from_fn(|i| [x20[i], s.r24[i], b.z[i]]);
    let (vel_local, gravity_y) = input_speed(&body.matrix, body.c_30_34_38);
    let e = InputAi {
        heights: s.heights,
        materials: s.materials,
        gravity_y,
        vel_local,
        wheels,
        sen_25b4: i32::from(j.trig.sin_q12(body.c_25b4)),
        dat_6c1a74: j.effective_count(),
        dat_6ea98c,
    };
    // `DAT_004bcf6c/70/84` per material: the same `.ls` rows used by the player.
    let n = j.surface_tables.len().max(j.resistances_q12.len());
    let materials: Vec<Material> = (0..n)
        .map(|m| {
            let t = j.surface_tables.get(m);
            Material {
                a6c: t.map_or(0, |t| t.grip),
                a70: j.resistances_q12.get(m).copied().unwrap_or(0),
                a84: t.map_or(0, |t| t.gap),
            }
        })
        .collect();
    let empty = lm24_data::car_wheel_distribution::Table::default();
    let (tab_pitching, tab_sway) = j
        .height_adjustment
        .as_ref()
        .map_or((&empty, &empty), |a| (&a.tab_pitching, &a.tab_sway));
    let sen = |i: usize| i32::from(j.trig.sin_q12(i as i32));
    let mut peek = fx.rand_below.clone();
    let rand_below_12 = peek.below(12);
    let rng = std::cell::Cell::new(*fx.rng);
    let rand_module = |n: i32| {
        let mut g = rng.get();
        let v = g.rand_module(n);
        rng.set(g);
        v
    };
    // The `Spawn*` of each particle right after its point, from the same `RandModulo` (P3).
    let spawner = std::cell::RefCell::new(fx.spawn.as_ref().and_then(|a| {
        Some(crate::race::Spawner {
            list: *a.lists.get(a.list)?,
            accumulated: *a.accumulated,
            ..a.model
        })
    }));
    let spawn = |ev: lm24_data::car_body_effects::Event, vel: i32| {
        if let Some(a) = spawner.borrow_mut().as_mut() {
            let mut g = rng.get();
            a.spawn(ev, vel, &mut g);
            rng.set(g);
        }
    };
    let with_spawner = spawner.borrow().is_some();
    let x = ExtraAi {
        materials: &materials,
        tab_pitching,
        tab_sway,
        sen: &sen,
        rand_below_12,
        effects: Some(EffectsAi {
            f1e9c: c.car.tyre_flat,
            f1e9d: c.car.tyre_worn,
            // The `FIREPOS` of this car's model.
            base_smoke: c.pieces.as_ref().map_or(fx.smoke_point, |p| p.firepos_206c),
            mode_eade4: j.mode_eade4,
            counter_fd860: j.counter_fd860,
            car_21c4: c.c_21c4,
            rain_706268: j.rain_706268(),
            rand_module: &rand_module,
            spawn: with_spawner
                .then_some(&spawn as &dyn Fn(lm24_data::car_body_effects::Event, i32)),
        }),
    };
    let car_538 = u8::from(c.car.stopped);
    let output = body_step_ai(&mut body, &e, car_538, &x);
    drop(x);
    *fx.rng = rng.get();
    if let (Some(a), Some(dest)) = (spawner.into_inner(), fx.spawn.as_mut()) {
        if let Some(l) = dest.lists.get_mut(dest.list) {
            *l = a.list;
        }
        *dest.accumulated = a.accumulated;
        dest.model.accumulated = a.accumulated;
    }
    // `+0x26cc`: the average of `local_164` of the wheels on the ground, for the `AiSenseTrack` of
    // the next step.
    c.ai.resource_speed = body.c_26cc;
    // `LM24_AI_BODY_TRACE=1`: the state of the body in each step (diagnostic).
    if std::env::var_os("LM24_AI_BODY_TRACE").is_some() {
        println!(
            "AI body: ran {} | 538 {} | heights {:?} mat {:?} | 2600 {} | throttle {} gear {} rpm {} | 25a4 {} 4ac {} | vel {:?} | pos {:?} | 6c1a74 {}",
            output.is_some(),
            car_538,
            e.heights,
            e.materials,
            body.c_2600,
            body.c_24f8,
            body.c_2520,
            body.c_2524,
            body.c_25a4,
            body.c_4ac,
            body.c_30_34_38,
            [body.c_18, body.c_1c, body.c_20],
            e.dat_6c1a74,
        );
        println!(
            "  flags 2518 {} 2519 {} 251a {} 251b {} | 25d0 {} | 20dc {} | force {:?} | 2154 {} | 2108 {:#x} | ang {:?} | m {:?} | dir {}",
            body.c_2518,
            body.c_2519,
            body.c_251a,
            body.c_251b,
            body.c_25d0,
            body.c_20dc,
            output.as_ref().map(|s| (s.local.engine_force, s.local.local_174, s.local.local_1c8)),
            body.c_2154,
            body.c_2108,
            body.c_8c_90_94,
            body.matrix,
            body.c_25b4,
        );
    }
    if let Some(s) = &output {
        if s.drawn {
            *fx.rand_below = peek;
        }
        // With the spawner the body already lit them.
        if !with_spawner {
            c.step_events.extend_from_slice(&s.events);
        }
        // body → `CarState`.
        let car = &mut c.car;
        car.pos = [body.c_18, body.c_1c, body.c_20];
        car.vel = body.c_30_34_38;
        car.ang_vel = body.c_8c_90_94;
        car.orient = body.matrix;
        car.gear = body.c_2520;
        // `+0x2600` (`0x4320a5`): the wheels on the ground. The next `CarDynamics` uses it to
        // choose `+0x2114`.
        car.state = body.c_2600;
        // `+0x25d4` (`0x4327a8`/`0x432837`/`0x4346a1`): stuck (the repositioner acts at 180).
        car.recovery_timer = body.c_25d4;
        // The wheel rotation (`+0x25a8` front, `+0x25a4` rear), as for the player.
        car.wheel_angle_inc = [body.c_25a8, body.c_25a4];
        c.ai.gear = body.c_2520;
        c.ai.gear_timer = body.c_25d0;
        c.ai.regime = body.c_2524;
        c.sound_engine = Some((body.c_2524, body.c_20e0));
    }
    c.body = Some(body);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_tires_follow_rain_and_draw() {
        assert_eq!(ai_tire_mode(10, 0, 0), 3);
        assert_eq!(ai_tire_mode(10, 0, 1), 2);
        assert_eq!(ai_tire_mode(99, 0, 2), 1);
        assert_eq!(ai_tire_mode(49, 0, 3), 1);
        assert_eq!(ai_tire_mode(50, 0, 3), 0);
        assert_eq!(ai_tire_mode(40, 0xa8c1, 3), 0);
        assert_eq!(ai_tire_mode(32, 0xe0ff, 3), 1);
        assert_eq!(ai_tire_mode(40, 0xe100, 3), 1);
    }

    #[test]
    fn stop_swap_tires_and_fills_store() {
        assert_eq!(tire_mode_in_stop(0, 0, 0xaf1), 3);
        assert_eq!(tire_mode_in_stop(0, 0, 0x5dd), 2);
        assert_eq!(tire_mode_in_stop(0, 0, 0x5dc), 1);
        assert_eq!(tire_mode_in_stop(0x32, 0, 0), 0);
        assert_eq!(tire_mode_in_stop(0x21, 0xb000, 0), 0);
        let mut k = CarAi {
            c_20e0: 8600,
            tires: lm24_data::wheel_car_tire::new_tires(0),
            ..Default::default()
        };
        for b in k.tires.iter_mut() {
            b[3] = 0x0b0_0000;
        }
        k.c_2090 = 0x10_0000;
        let mut requested = false;
        stop_435900(&mut k, || { requested = true; 99 }, 0, 0, 1, 1);
        assert!(requested);
        assert_eq!(k.c_209c, 8600);
        assert_eq!(k.tires, lm24_data::wheel_car_tire::new_tires(0));
        assert_eq!(k.c_2090, 0x100_0000);
        for b in k.tires.iter_mut() {
            b[3] = 0x0d0_0000;
        }
        k.c_2090 = 0x10_0000;
        stop_435900(&mut k, || panic!("no draw"), 0, 0, 1, 1);
        assert_eq!(k.c_2090, 4 * 0x0d0_0000 >> 2);
        k.c_2090 = 0;
        stop_435900(&mut k, || 0, 0, 0, 1, 0);
        assert_eq!(k.c_2090, 0x100_0000);
    }

    #[test]
    fn ai_fuel_is_half_with_mode_1() {
        assert_eq!(ai_fuel(1, 0, 0), 0x80_0000);
        assert_eq!(ai_fuel(0, 0, 0), 0x100_0000);
        assert_eq!(ai_fuel(1, 1, 0), 0x100_0000);
    }

    #[test]
    fn start_car_has_cut_in_regime_maximum() {
        let mut fields = [0i32; 27];
        fields[6] = 1;
        fields[7] = 3;
        fields[8] = 410;
        fields[11] = 64 * 900;
        fields[13] = 5 << 12;
        let mut engine = PlayerEngine::default();
        engine.cut = 6000;
        engine.relations = [1, 2, 3, 4, 5, 6, 7];
        let geometry = WheelGeometry {
            car_20fc: 9,
            car_2100: 10,
            ..Default::default()
        };
        let f = AiBodySources {
            fields: &fields,
            engine: &engine,
            geometry: &geometry,
            adjustment: None,
        };
        let c = start_car_ai(&f, 2, 0x100_0000);
        assert_eq!(c.c_209c, engine.rpm_max);
        assert_eq!((c.c_26ec, c.c_26f0), BASE_IS_K_PER_MODE[2]);
        assert_eq!((c.c_272c, c.c_2730), BASE_IS_K_PER_MODE[2]);
        assert_eq!(c.c_211c, [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(c.rel_2120(0), 1);
        assert_eq!((c.c_08, c.c_20d4, c.c_2114), (900, 7, 53));
        assert_eq!((c.c_20fc, c.c_2100, c.c_2154, c.c_2504), (9, 10, 1, 410));
    }

    /// Each opponent's `+0x26e4` is that of `FUN_00421470`: the kept view `DAT_006eae38` (0..2),
    /// on the grid and in the repositioner; the 3 of `Cars_InitReplays` is only the player's.
    #[test]
    fn the_opponent_26e4_is_the_kept_view_of_the_setup() {
        let mut c = crate::simulation_binding::tests::race(2);
        assert!(c.ai.iter().all(|k| k.view_26e4 <= 2));
        let k = &mut c.ai[0];
        k.view_26e4 = 3;
        restore_by_repositioner(k, [0; 3], [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000], false);
        assert!(k.view_26e4 <= 2, "{}", k.view_26e4);
    }
}
