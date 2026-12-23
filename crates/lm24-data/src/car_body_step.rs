//! The complete step of the player's body (`CarUpdateBodyPlayer`, `0x43a6a0`) as a pure function,
//! [`body_step_player`], which chains the ported stages in the original's order:
//!
//! 1. [`new_player_body`], twice: the first pass only gives the local velocity fed back into the
//!   second;
//! 2. the wheel requests (solver) and 4× [`generic_block`], then [`location_sum_188`],
//!   [`counter_decay`] and [`moment_limits`];
//! 3. the effects and the sum of the forces;
//! 4. the limiter, `distribute` (suspension) and the damping/closing.

use crate::car_player_body::{new_player_body, BodyInputPlayer, BodyOutputPlayer};
use crate::car_wheel_distribution::{distribute, Input as DistributionInput, State, Table};
use crate::car_body_effects::{
    body_effects_with, step_sound_of_rotate, EffectInput, StateSoundOfRotate, Event,
};
use crate::car_step_closing::{
    stopped_damping, apply_closing_rotations, rotation_limiter, rotate_to_location, rotate_to_world,
    LimiterInput, LimiterOutput, LocalSpeeds,
};
use crate::car_torque_forces::{
    slot_heights, sum_binary_forces, ceilings, HeightInput, SumInput, CeilingInput,
    HeightOutput, SumOutput, CeilingOutput,
};
use crate::car_tire::{
    generic_block, tail, counter_decay, div_c, moment_limits, location_sum_188,
    TailInput, WheelInput, DecayInput, LimitInput, Wheel, TailOutput,
    WheelOutput, DecayOutput, LimitOutput, SurfaceTable,
};
use crate::car_suspension_solver::{
    fixed_sqrt, wheel_requests, SolverConstants, RequestInput, SolverBranch,
};

/// Everything the step reads besides [`BodyInputPlayer`].
pub struct StepInput<'a> {
    /// The first stage. `body.car_30_34_38` is ignored (replaced by the feedback).
    pub body: BodyInputPlayer<'a>,
    /// `step_omega_location`; goes into `rot[0]` of the closing.
    pub local_60: i32,
    /// Ignored: the step recomputes it from the fed back velocity. Kept for compatibility.
    pub local_20_b: i32,
    /// `C+0x20` and `A+0x20` (the x arms of the wheels).
    pub i_var33: i32,
    pub i_var14: i32,
    /// `car+0xa4..0xb4` (9 × i16) = `DAT_006c9b20` (`FUN_004479e0`, l.799).
    pub matrix: [i16; 9],
    /// Request per wheel `[A (38,3c), B (40,44), C (28,2c), D (30,34)]` on entry to the solver;
    /// only survives in some branches of `car+0x2154`.
    pub initial_request: [[i32; 2]; 4],
    /// `Some` ⇒ uses these requests in the blocks instead of calling `wheel_requests` (tests).
    pub fixed_requests: Option<[[i32; 2]; 4]>,
    /// `car+0x25a4` before the solver (passed on in the branches that do not write it).
    pub car_25a4: i32,
    /// `car+0x1ec8`.
    pub car_1ec8: i32,
    /// Base of each [`WheelInput`], in [`Wheel`] order. The step fills in the request, share,
    /// divisor, material and table.
    pub wheels: [WheelInput; 4],
    /// Rows `4bcf6c/74/84` per wheel, in [`Wheel`] order.
    pub tables: [SurfaceTable; 4],
    /// Column `0x4bcf70` by material (tail).
    pub tab_4bcf70: &'a [i32],
    /// The previous `car+0x4ac` (used if the body does not write it).
    pub car_4ac: i32,
    /// `car+0x2114`, `0x24f4`, `0x25b4` (decay / `car+0x2560`).
    pub car_2114: i32,
    pub car_24f4: i32,
    pub car_25b4: i32,
    /// `car+0x20e0` (limits), `car+0x518`, `car+0x7c` (ceilings), `car+0x520` (distribution).
    pub car_20e0: i32,
    pub car_518: i32,
    pub car_7c: i32,
    pub car_520: i32,
    /// Limiter: `car+0x25e5`, `car+0x20a0`, `car+0x2528`, `car+0x20e8`.
    pub car_25e5: u8,
    pub car_20a0: bool,
    pub car_2528: i32,
    pub car_20e8: i32,
    /// What `RandBelow(0xc)` would return (only consumed by the limiter).
    pub rand_below_12: i32,
    /// Tables `car+0x22a8` and `car+0x23c8`.
    pub tab_pitching: &'a Table,
    pub tab_sway: &'a Table,
    /// `DAT_004b619a[i & 0xfff]`.
    pub sen: &'a dyn Fn(usize) -> i32,
    /// `car+0x1e9c` / `car+0x1e9d` != 0 (smoke).
    pub car_1e9c: bool,
    pub car_1e9d: bool,
    /// `car+0x206c/70/74` (smoke base, `FIREPOS` of `lmcars.ls`).
    pub base_smoke: [i32; 3],
    /// `DAT_006eade4` (default 0 ⇒ no splashes).
    pub mode_eade4: i32,
    /// `DAT_006fd860` (counter).
    pub counter_fd860: i32,
    /// `car+0x21c4 == 0` (l.1995).
    pub car_21c4_zero: bool,
    /// `DAT_006c1ab0` (signed).
    pub dat_6c1ab0: i32,
    /// `*(car+0x2770)+0x20/24/28` and `*(car+0x2774)+0x20/24/28`.
    pub wheel_2770: [i32; 3],
    pub wheel_2774: [i32; 3],
    /// `DAT_004bc816 == 0` (default `false` ⇒ no sound).
    pub dat_4bc816_zero: bool,
    /// `DAT_006c9560/6564` on entry (persistent state of the rolling sound).
    pub sound_of_rotate: StateSoundOfRotate,
    /// `RandModulo(n)` of the effects (default `|_| 0`).
    pub rand_module: &'a dyn Fn(i32) -> i32,
    /// Who spawns each particle right after its point (the `Spawn*` inside the body, from the same
    /// `RandModulo`); `None` only returns the events.
    pub spawn: Option<crate::car_body_effects::Spawn<'a>>,
}

/// Everything the step writes.
#[derive(Debug, Clone, Default)]
pub struct StepOutput {
    /// `false` ⇒ `car+0x538 != 0`, everything else stays at its default.
    pub executed: bool,
    /// The first stage (second pass).
    pub body: BodyOutputPlayer,
    /// The fed back `car+0x30/34/38`; the final one is in `car_30_34_38`.
    pub car_30_34_38_l766: [i32; 3],
    /// Outputs of the blocks, in [`Wheel`] order `[A, B, C, D]`.
    pub wheels: [WheelOutput; 4],
    pub local_188: i32,
    pub decay: DecayOutput,
    /// `car+0x20a8`, `0x20ac`, `0x259c` (sums of the block increments).
    pub car_20a8: i32,
    pub car_20ac: i32,
    pub car_259c: i32,
    pub limits: LimitOutput,
    /// `car+0x2574/78/7c/80` and the smoke.
    pub tail: TailOutput,
    pub sum: SumOutput,
    pub ceilings: CeilingOutput,
    /// `car+0x2560 = car+0x25b4` (l.2133).
    pub car_2560: i32,
    /// What the limiter receives.
    pub local_150_pos_2135: i32,
    /// State of `distribute` (heights `fc/10c/114/124` = `[C, D, A, B]`, `car+0xa4..`).
    pub state: Option<State>,
    pub heights: HeightOutput,
    /// Final velocities after the damping.
    pub speeds: LocalSpeeds,
    /// `car+0x8c/90/94` (l.2552) e `car+0x30/34/38` (l.2553).
    pub car_8c_90_94: [i32; 3],
    pub car_30_34_38: [i32; 3],
    pub limiter: LimiterOutput,
    /// `car+0x2108 = local_134` (l.2656), `car+0x2598 = local_154` (l.2589).
    pub car_2108: u32,
    pub car_2598: i32,
    /// The effective `car+0x4ac` and `car+0x2190` on entry to the blocks.
    pub car_4ac: i32,
    pub car_2190: i32,
    /// Requests given to the blocks `[A, B, C, D]` (computed or fixed).
    pub requests: [[i32; 2]; 4],
    /// Branch of the solver; `None` if the requests came from `fixed_requests`/`initial_request`.
    pub request_branch: Option<SolverBranch>,
    /// `car+0x25a4` after the solver (goes into `StepInput::car_25a4` in the next step); without
    /// the solver it is passed on.
    pub car_25a4: i32,
    /// Effects (smoke/splashes), in the original's order.
    pub events: Vec<Event>,
    /// `DAT_006c9560/6564` after the rolling sound.
    pub sound_of_rotate: StateSoundOfRotate,
    /// Id for `g_dwComPlay` (`0x90/0x91/0x92`) requested in this step.
    pub sound_of_rotate_request: Option<u32>,
}

/// `(i_var33, i_var14)` = `(*(car+0x2768)+0x20, *(car+0x2770)+0x20)` from the `+0x20` (local x) of
/// slots 1 and 3.
pub fn lateral_i_var33_i_var14(slot1_x: i32, slot3_x: i32) -> (i32, i32) {
    (slot1_x.wrapping_neg(), slot3_x.wrapping_neg())
}

fn ratio(r: &[i32], i: i32) -> i32 {
    usize::try_from(i)
        .ok()
        .and_then(|i| r.get(i))
        .copied()
        .unwrap_or(0)
}

/// Chains `CarUpdateBodyPlayer`. See the module documentation.
pub fn body_step_player(e: &StepInput) -> StepOutput {
    // --- first stage, with the feedback of the velocity ---
    let first = new_player_body(&e.body);
    if !first.executed {
        return StepOutput::default();
    }
    let vel_world = rotate_to_world(&e.matrix, first.vel_local_448b50);
    let mut ec = e.body.clone();
    ec.car_30_34_38 = vel_world;
    // `FUN_00448bf0(…, car+0x30/34/38)` reads the velocity just written, already corrected.
    let local_b = rotate_to_location(&e.matrix, vel_world);
    ec.local_24_b = local_b[0];
    ec.local_1c_b = local_b[2];
    let local_20_b = local_b[1];
    let body = new_player_body(&ec);
    let c = &ec;

    let car_4ac = body.car_4ac.unwrap_or(e.car_4ac);
    let car_2190 = body.car_2190;
    let l1c = c.local_1c_b;
    let slices = body.slices.map_or([0; 4], |f| f.slices);
    // materials `[C, D, A, B]` -> Wheel order `[A, B, C, D]`
    let mat = [
        c.idx_materials[2],
        c.idx_materials[3],
        c.idx_materials[0],
        c.idx_materials[1],
    ];

    // --- requests ---
    let (requests, request_branch, car_25a4) = match (e.fixed_requests, body.slices) {
        (Some(p), _) => (p, None, e.car_25a4),
        (None, None) => (e.initial_request, None, e.car_25a4),
        (None, Some(f)) => {
            // `[C, D, A, B]` -> `[A, B, C, D]`
            let ord = |v: [i32; 4]| [v[2], v[3], v[0], v[1]];
            let base = (0x1000i32.wrapping_sub(c.car_2090 >> 17)).wrapping_mul(c.car_20dc) >> 12;
            let local_154 =
                (base.wrapping_mul(body.curve_iva32) >> 12).wrapping_mul(c.car_24f8) >> 12;
            let ep = RequestInput {
                dat_006c1a74: c.dat_006c1a74,
                car_2519: c.car_2519,
                car_2524: c.car_2524,
                car_2154: c.car_2154,
                car_2504: c.car_2504,
                car_2518: c.car_2518,
                car_2520: body.car_2520,
                ratios_2120: c.ratios_2120,
                car_20d0: c.car_20d0,
                car_25a4: e.car_25a4,
                car_25a8: c.car_25a8_in,
                car_4ac: e.car_4ac,
                car_2508: c.car_2508,
                car_250c: c.car_250c,
                car_251a: c.car_251a,
                car_25a0: c.car_25a0,
                car_2190: c.car_2190,
                car_257c: c.car_257c,
                car_2580: c.car_2580,
                car_24f8: c.car_24f8,
                car_25d0: body.car_25d0,
                car_2528: e.car_2528,
                car_20e8: e.car_20e8,
                car_1ec8: e.car_1ec8,
                car_c: c.car_c,
                local_1c: c.local_1c_b,
                local_24: c.local_24_b,
                local_5c: c.local_5c,
                local_58: c.local_58,
                local_148: body.local_148,
                local_154,
                sen_25b4: c.sen_25b4,
                wheel_134: ord(c.wheel_134),
                wheel_24_minus_134: ord(c.wheel_24_minus_134),
                pos_c_28: c.pos_c_28,
                pos_a_28: c.pos_a_28,
                pos_c_20: e.i_var33,
                pos_a_20: e.i_var14,
                initial_request: e.initial_request,
            };
            let sp = wheel_requests(&ep, &f, &SolverConstants::FROM_GAME, fixed_sqrt);
            (sp.requests, Some(sp.branch), sp.car_25a4)
        }
    };

    // --- the 4 blocks ---
    let mut sr = [WheelOutput::default(); 4];
    for r in Wheel::ALL {
        let i = r as usize;
        let mut er = e.wheels[i];
        er.request_38 = requests[i][0];
        er.request_3c = requests[i][1];
        er.location_slice_200 = slices[i];
        er.location_divider_1fc = slices[Wheel::B as usize];
        er.location_material_16c = mat[i];
        er.table = e.tables[i];
        er.car_4ac = car_4ac;
        er.car_2190 = car_2190;
        er.local_1c = l1c;
        er.car_262c = l1c;
        er.car_2520 = body.car_2520;
        er.car_2500 = c.car_2500;
        er.car_24f8 = c.car_24f8;
        er.car_2519 = c.car_2519;
        sr[i] = generic_block(&er, r.kind());
    }
    let [a, b, cc, d] = sr;
    // `[C, D, A, B]`
    let w = [cc, d, a, b];
    let local_188 = location_sum_188(&sr);

    let sum_inc = |f: fn(&WheelOutput) -> i32, v: [WheelOutput; 2]| f(&v[0]).wrapping_add(f(&v[1]));
    let car_20a8 = sum_inc(|s| s.inc_20ac, [cc, d]);
    let car_20ac = sum_inc(|s| s.inc_20ac, [a, b]);
    let car_259c = sr.iter().fold(0i32, |x, s| x.wrapping_add(s.inc_259c));

    // --- l.1829–1857 ---
    let decay = counter_decay(&DecayInput {
        local_188,
        car_25b4: e.car_25b4,
        car_24f4: e.car_24f4,
        car_263c: cc.inc_2644,
        car_2640: d.inc_2644,
        car_2644: a.inc_2644,
        car_2648: b.inc_2644,
        car_2114: e.car_2114,
    });

    // --- l.1858–1888 ---
    let limits = moment_limits(&LimitInput {
        local_3c: a.local_3c,
        local_44: b.local_3c,
        car_2524: c.car_2524,
        car_20e0: e.car_20e0,
        car_2190,
        car_4ac,
    });

    // --- l.1889–1906 ---
    let tail_s = tail(&TailInput {
        car_262c: body.car_262c,
        materials: body.car_2624_a_2627.map(|m| m as i8),
        tab_4bcf70: e.tab_4bcf70,
        accumulators: w.map(|s| s.location_accumulator_190),
    });

    // --- smoke, splashes and rolling sound (before the sum of the forces) ---
    let events = body_effects_with(
        &EffectInput {
            f1e9c: e.car_1e9c,
            f1e9d: e.car_1e9d,
            base_smoke: e.base_smoke,
            matrix: e.matrix,
            pos_18_1c_20: body.car_18_1c_20,
            mode_eade4: e.mode_eade4,
            vel_262c: body.car_262c,
            counter_fd860: e.counter_fd860,
            car_21c4_zero: e.car_21c4_zero,
            dat_6c1ab0: e.dat_6c1ab0,
            local_16c: mat[0],
            local_174: mat[1],
            wheel_2770: e.wheel_2770,
            wheel_2774: e.wheel_2774,
            smoke: tail_s.smoke,
        },
        |n| (e.rand_module)(n),
        e.spawn,
    );
    let mut sound_of_rotate = e.sound_of_rotate;
    let sound_of_rotate_request = step_sound_of_rotate(
        &mut sound_of_rotate,
        e.dat_4bc816_zero,
        [mat[1], mat[0], mat[2], mat[3]],
    );

    // --- l.2116–2132 ---
    let sum = sum_binary_forces(&SumInput {
        local_24: c.local_24_b,
        forces_x: w.map(|s| s.local_38),
        local_1d0: limits.local_1d0,
        local_2c: cc.local_3c,
        local_34: d.local_3c,
        local_1c: l1c,
        local_3c: a.local_3c,
        local_44: b.local_3c,
        i_var33: e.i_var33,
        i_var44: c.wheel_24_minus_134[0],
        i_var31: c.pos_c_28,
        i_var26: c.wheel_24_minus_134[1],
        i_var14: e.i_var14,
        i_var27: c.wheel_24_minus_134[2],
        i_var25: c.pos_a_28,
        i_var36: c.wheel_24_minus_134[3],
        local_5c: c.local_5c,
        car_0c: c.car_c,
    });

    // --- l.2133–2138 ---
    let mut local_150 = body.local_150;
    if 0 < body.car_25d0 {
        let q = div_c(l1c.wrapping_shl(12), c.car_20d0);
        local_150 = (q.wrapping_mul(0x708) >> 0x12)
            .wrapping_mul(ratio(c.ratios_2120, body.car_2520))
            >> 0xc;
    }

    // --- l.2140–2168 ---
    let ceilings_s = ceilings(&CeilingInput {
        car_2564: body.car_2564,
        car_256c: body.car_256c,
        local_e8: sum.local_e8,
        car_0c: c.car_c,
        car_518: e.car_518,
        car_7c: e.car_7c,
    });

    // --- l.2169–2413 ---
    let ed = DistributionInput {
        flags_2108: c.car_2108,
        local_134: body.sum.local_134,
        ivar15: c.car_25e8_25ec_25f0_25f4[2],
        ivar20: c.car_25e8_25ec_25f0_25f4[3],
        ivar32: c.car_20fc,
        ivar34: c.car_2100,
        ivar31: c.pos_c_28,
        ivar25: c.pos_a_28,
        ivar33: e.i_var33,
        ivar14: e.i_var14,
        car_2568: body.car_2568,
        car_0c: c.car_c,
        car_520: e.car_520,
        local_e8: ceilings_s.local_e8,
        local_e0: sum.local_e0,
        local_20c: ceilings_s.local_20c,
        local_194: ceilings_s.local_194,
        tab_pitching: e.tab_pitching,
        tab_sway: e.tab_sway,
        mat_b20: e.matrix,
        sen: e.sen,
        sway_ceiling: None,
    };
    let mut est = State {
        local_fc: body.slot_heights[0],
        local_10c: body.slot_heights[1],
        local_114: body.slot_heights[2],
        local_124: body.slot_heights[3],
        local_60: e.local_60,
        local_58: c.local_58,
        local_17c: c.car_25e8_25ec_25f0_25f4[0],
        local_180: c.car_25e8_25ec_25f0_25f4[1],
        matrix: e.matrix,
    };
    distribute(&ed, &mut est);

    // --- l.2414–2553 ---
    let vel = stopped_damping(
        car_4ac,
        body.car_2600,
        [est.local_60, sum.local_5c, est.local_58],
        [sum.local_24, local_20_b],
        sum.local_214,
    );
    let (car_8c_90_94, car_30_34_38) = apply_closing_rotations(
        &e.matrix, vel.rot[0], vel.rot[1], vel.rot[2], vel.vel[0], vel.vel[1], vel.vel[2],
    );

    // --- l.2554–2578 ---
    let heights = slot_heights(&HeightInput {
        local_fc: est.local_fc,
        local_10c: est.local_10c,
        local_114: est.local_114,
        local_124: est.local_124,
        axis: [
            i32::from(est.matrix[1]),
            i32::from(est.matrix[4]),
            i32::from(est.matrix[7]),
        ],
        car_pos: body.car_18_1c_20,
    });

    // --- l.2589–2655 ---
    let g = body.car_2520;
    let limiter = rotation_limiter(
        &LimiterInput {
            car_25e5: e.car_25e5,
            car_2524: c.car_2524,
            car_209c: c.car_209c,
            car_20a0: e.car_20a0,
            local_150,
            local_148: body.local_148,
            car_2528: e.car_2528,
            car_2519: c.car_2519,
            car_25d0: body.car_25d0,
            car_20e8: e.car_20e8,
            car_2520: g,
            ratio_211c: ratio(c.ratios_2120, g.wrapping_sub(1)),
            ratio_2120: ratio(c.ratios_2120, g),
        },
        || e.rand_below_12,
    );

    StepOutput {
        executed: true,
        car_30_34_38_l766: vel_world,
        wheels: sr,
        local_188,
        decay,
        car_20a8,
        car_20ac,
        car_259c,
        limits,
        tail: tail_s,
        sum,
        ceilings: ceilings_s,
        car_2560: e.car_25b4,
        local_150_pos_2135: local_150,
        state: Some(est),
        heights,
        speeds: vel,
        car_8c_90_94,
        car_30_34_38,
        limiter,
        car_2108: body.sum.local_134,
        car_2598: body.local_154,
        car_4ac,
        car_2190,
        requests,
        request_branch,
        car_25a4,
        events,
        sound_of_rotate,
        sound_of_rotate_request,
        body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car_wheel_regime::SumMaterial;

    #[test]
    fn panoz_137_lateral_is_122() {
        assert_eq!(lateral_i_var33_i_var14(-137, -122), (137, 122));
    }

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
    const TAB: Table = [[crate::car_wheel_distribution::Coef {
        o00: 0,
        o02: 0,
        o04: 0,
        o06: 0,
        o08: 0,
        o0a: 0,
        o0e: 0,
        o10: 0,
        o14: 0,
        o16: 0,
        i18: 0,
        i1c: 0,
    }; 3]; 3];
    static SEN: fn(usize) -> i32 = |i| i as i32;

    fn input<'a>(body: BodyInputPlayer<'a>) -> StepInput<'a> {
        StepInput {
            body,
            local_60: 0,
            local_20_b: 0,
            i_var33: 0,
            i_var14: 0,
            matrix: ID,
            initial_request: [[0; 2]; 4],
            fixed_requests: Some([[0; 2]; 4]),
            car_25a4: 0,
            car_1ec8: 0,
            wheels: [WheelInput::default(); 4],
            tables: [SurfaceTable::default(); 4],
            tab_4bcf70: &[],
            car_4ac: 0,
            car_2114: 1000,
            car_24f4: 0,
            car_25b4: 0,
            car_20e0: 0x400,
            car_518: 0,
            car_7c: 0,
            car_520: 0,
            car_25e5: 0,
            car_20a0: false,
            car_2528: 0,
            car_20e8: 0,
            rand_below_12: 0,
            tab_pitching: &TAB,
            tab_sway: &TAB,
            sen: &SEN,
            car_1e9c: false,
            car_1e9d: false,
            base_smoke: [0; 3],
            mode_eade4: 0,
            counter_fd860: 0,
            car_21c4_zero: false,
            dat_6c1ab0: 0,
            wheel_2770: [0; 3],
            wheel_2774: [0; 3],
            dat_4bc816_zero: false,
            sound_of_rotate: StateSoundOfRotate::default(),
            rand_module: &RAND0,
            spawn: None,
        }
    }

    static RAND0: fn(i32) -> i32 = |_| 0;

    #[test]
    fn smoke_1e9c_and_1e9d_arrive_output() {
        let mut e = input(BodyInputPlayer::default());
        e.car_1e9c = true;
        assert_eq!(body_step_player(&e).events.len(), 4);
        e.car_1e9c = false;
        e.car_1e9d = true;
        let ev = body_step_player(&e).events;
        assert_eq!(ev.len(), 2);
        assert!(ev.iter().all(|x| matches!(x, Event::Smoke2(_))));
        e.car_1e9d = false;
        assert!(body_step_player(&e).events.is_empty());
    }

    #[test]
    fn splashes_need_from_mode_1_and_speed() {
        let mut e = input(BodyInputPlayer::default());
        e.mode_eade4 = 1;
        assert!(body_step_player(&e).events.is_empty());
        let body = BodyInputPlayer {
            car_262c: 5000,
            ..Default::default()
        };
        let mut e = input(body);
        e.mode_eade4 = 1;
        let s = body_step_player(&e);
        let expected = crate::car_body_effects::fire_splashes(1, s.body.car_262c, 0);
        assert_eq!(!s.events.is_empty(), expected);
        if expected {
            assert!(s
                .events
                .iter()
                .all(|x| matches!(x, Event::Surface { .. })));
        }
    }

    #[test]
    fn sound_of_rotate_runs_and_returns_state() {
        let mut e = input(BodyInputPlayer::default());
        e.dat_4bc816_zero = true;
        e.sound_of_rotate = StateSoundOfRotate {
            active: true,
            counter: 0x1e,
        };
        let s = body_step_player(&e);
        assert_eq!(s.sound_of_rotate_request, Some(0x92));
        assert!(!s.sound_of_rotate.active);
        e.dat_4bc816_zero = false;
        e.sound_of_rotate = StateSoundOfRotate {
            active: true,
            counter: 0x1e,
        };
        let s = body_step_player(&e);
        assert_eq!(s.sound_of_rotate_request, None);
        assert_eq!(s.sound_of_rotate.counter, 0x1e);
    }

    #[test]
    fn stopped_car_everything_zero_does_not_enter_in_panic() {
        let s = body_step_player(&input(BodyInputPlayer::default()));
        assert!(s.executed && s.body.executed);
        assert!(s.wheels.iter().all(|r| r.local_38 == 0 && r.local_3c == 0));
        assert_eq!(s.local_188, 0);
        assert_eq!(s.car_30_34_38, [0; 3]);
        assert_eq!(s.car_8c_90_94, [0; 3]);
        assert_eq!(s.sum.local_24, 0);
        assert_eq!(s.car_2108, 0);
        assert_eq!(s.limiter.car_2528, 0x2ee);
        assert_eq!(s.heights.car_pos, [0, -0x83, 0]);
    }

    #[test]
    fn car_538_does_not_execute() {
        let body = BodyInputPlayer {
            car_538: 1,
            ..Default::default()
        };
        let s = body_step_player(&input(body));
        assert!(!s.executed && s.state.is_none());
    }

    static RATIOS: [i32; 3] = [-4096, 4096, 8192];

    fn scenery_4_wheels() -> StepInput<'static> {
        let mut body = BodyInputPlayer {
            slot_heights: [10, 20, 30, 40],
            car_78: 100,
            car_20fc: 1,
            car_2100: 1,
            car_a6_ac_b2: [0x1000, 0, 0],
            car_20d0: 4096,
            car_2524: 2000,
            car_c: 0x1000,
            ratios_2120: &RATIOS,
            car_2194: 100_000,
            local_1c_b: 64,
            ..Default::default()
        };
        body.sum_materials = [SumMaterial {
            field_6c: 10,
            field_70: 0,
            field_84: 1,
        }; 4];
        let mut e = input(body);
        for r in e.wheels.iter_mut() {
            r.car_272c = 1 << 16;
            r.car_2730 = 1;
            r.car_2164 = 1;
            r.car_4ac = 0;
        }
        for t in e.tables.iter_mut() {
            t.grip = 0x1000;
            t.gap = 1;
        }
        e
    }

    #[test]
    fn four_wheels_chain_c_d_b() {
        let mut e = scenery_4_wheels();
        let fixed = [[1000, 100], [2000, 200], [4000, 400], [8000, 800]];
        e.fixed_requests = Some(fixed);
        let s = body_step_player(&e);
        assert_eq!(s.requests, fixed);
        assert_eq!(s.request_branch, None);
        assert!(s.executed);
        assert_eq!(s.body.sum.local_134, 0xf, "4 wheels in contact");
        assert!(!s.body.without_load);
        let f = s.body.slices.expect("shares");
        assert!(f.slices.iter().all(|&x| x > 0));

        let l1c = s.body.car_262c;
        for r in Wheel::ALL {
            let i = r as usize;
            let mut er = e.wheels[i];
            er.request_38 = fixed[i][0];
            er.request_3c = fixed[i][1];
            er.location_slice_200 = f.slices[i];
            er.location_divider_1fc = f.slices[1];
            er.table = e.tables[i];
            er.car_4ac = s.car_4ac;
            er.car_2190 = s.car_2190;
            er.local_1c = l1c;
            er.car_262c = l1c;
            er.car_2520 = s.body.car_2520;
            assert_eq!(s.wheels[i], generic_block(&er, r.kind()), "wheel {r:?}");
        }
        let [a, b, c, d] = s.wheels;
        assert_ne!(a.local_38, c.local_38, "different wheels");
        assert_eq!(
            s.sum.local_24,
            c.local_38 + d.local_38 + a.local_38 + b.local_38
        );
        assert_eq!(s.limits.sum, a.local_3c + b.local_3c);
        assert_eq!(
            s.sum.local_214,
            s.limits.local_1d0 + c.local_3c + d.local_3c + l1c
        );
        assert_eq!(
            s.tail.forces[0], c.location_accumulator_190,
            "tail[0] = C (tab at zero)"
        );
        assert_eq!(s.tail.forces[2], a.location_accumulator_190);
        assert_eq!(s.tail.forces[3], b.location_accumulator_190);
        assert_eq!(s.tail.forces[1], d.location_accumulator_190);
        assert_eq!(s.car_30_34_38_l766, s.body.vel_local_448b50);
    }

    #[test]
    fn computed_requests_arrive_to_block_of_each_wheel() {
        let mut e = scenery_4_wheels();
        e.fixed_requests = None;
        e.body.car_2154 = 1;
        e.initial_request = [[7, 8], [9, 10], [11, 12], [13, 14]];
        let s = body_step_player(&e);
        assert!(s.executed && !s.body.without_load);
        assert_eq!(s.request_branch, Some(SolverBranch::MainText));
        assert_ne!(s.requests, e.initial_request, "the solver rewrites the requests");
        let f = s.body.slices.expect("shares");
        let l1c = s.body.car_262c;
        for r in Wheel::ALL {
            let i = r as usize;
            let mut er = e.wheels[i];
            er.request_38 = s.requests[i][0];
            er.request_3c = s.requests[i][1];
            er.location_slice_200 = f.slices[i];
            er.location_divider_1fc = f.slices[1];
            er.table = e.tables[i];
            er.car_4ac = s.car_4ac;
            er.car_2190 = s.car_2190;
            er.local_1c = l1c;
            er.car_262c = l1c;
            er.car_2520 = s.body.car_2520;
            assert_eq!(s.wheels[i], generic_block(&er, r.kind()), "wheel {r:?}");
        }
        let mut f2 = scenery_4_wheels();
        f2.body.car_2154 = 1;
        f2.fixed_requests = Some([[0; 2]; 4]);
        assert_ne!(body_step_player(&f2).wheels, s.wheels);
    }

    #[test]
    fn branch_input_keeps_initial_request() {
        let mut e = scenery_4_wheels();
        e.fixed_requests = None;
        e.body.car_2154 = 0;
        e.initial_request = [[7, 8], [9, 10], [11, 12], [13, 14]];
        let s = body_step_player(&e);
        assert_eq!(s.request_branch, Some(SolverBranch::Input));
        assert_eq!(s.requests, e.initial_request);
    }
}
