//! The new body of `CarUpdateBodyPlayer` (`0x43a6a0`) as a pure function, [`new_player_body`].
//! Composes [`sum_per_wheel`], [`power_curve`], [`wheel_slices`], [`fixed_sqrt`] with
//! [`SolverConstants::FROM_GAME`] and [`location_adjustment_f0`].

use crate::car_tire::{abs_c, div_c, vec_scale};
use crate::car_wheel_regime::{power_curve, sum_per_wheel, SumMaterial, WheelSum};
use crate::car_sim::magic_div;
use crate::car_suspension_solver::{
    location_adjustment_f0, wheel_slices, fixed_sqrt, SolverConstants, SliceInput,
    SliceOutput,
};
use crate::car_table_21d0::InputTable21D0;

/// `DAT_0049c6e8` (`0x55555556`, ≈1/3), `>> 0x20`.
const MAGIC_C6E8: u32 = 0x5555_5556;

/// Everything this stage reads. Names = offsets `car+0x…` (or stack locals).
#[derive(Debug, Clone, Default)]
pub struct BodyInputPlayer<'a> {
    /// `car+0x538`: the stage only runs with `0`.
    pub car_538: u8,
    /// Heights per slot `[C, D, A, B]`.
    pub slot_heights: [i32; 4],
    /// `car+0x78` (`iVar31`, l.592).
    pub car_78: i32,
    /// `y(Mᵀ·(0,−0x83,0))`; in the game it comes from `simulation_step::seat_y`.
    pub iva35: i32,
    /// `car+0x20fc` (`iVar32`, l.594/800).
    pub car_20fc: i32,
    /// `car+0x2100` (`iVar34`, l.642/801).
    pub car_2100: i32,
    /// Material index per slot `[C, D, A, B]`.
    pub idx_materials: [i32; 4],
    /// `4bcf6c/70/84` of the material of each slot.
    pub sum_materials: [SumMaterial; 4],
    /// `DAT_004bcf80 + mat*0x60` (R) per slot, only for [`location_adjustment_f0`].
    pub table_4bcf80: [i32; 4],
    /// `DAT_004bcfc6[mat*0x60]` per slot. `None` ⇒ `25e0` untouched (nothing in the executable
    /// reads `25e0`).
    pub flag_4bcfc6: Option<[u8; 4]>,
    /// `car+0x262c` (before the step).
    pub car_262c: i32,
    /// `car+0x2108` (l.603).
    pub car_2108: u32,
    /// `car+0x25e8/25ec/25f0/25f4` `[C, D, A, B]` (l.588–591).
    pub car_25e8_25ec_25f0_25f4: [i32; 4],
    /// `car+0x2154`.
    pub car_2154: i32,
    /// `car+0x530` before.
    pub car_530: i32,
    /// `car+0x2600` before.
    pub car_2600: i32,
    /// `car+0x25e0` before.
    pub car_25e0: i32,
    /// `car+0x25a8` before; in the game it is the one of the previous body step (`car_25a8_body`).
    pub car_25a8_in: i32,
    /// Table `car+0x21d0` (9 entries, `[front·3 + rear]`).
    pub table_21d0: [InputTable21D0; 9],
    /// `car+0x18/1c/20`.
    pub car_18_1c_20: [i32; 3],
    /// `car+0xa6`, `0xac`, `0xb2` (i16 of the matrix).
    pub car_a6_ac_b2: [i32; 3],
    /// The local velocity before the gravity is applied.
    pub local_24_a: i32,
    pub local_20_a: i32,
    pub local_1c_a: i32,
    /// `car+0x30/34/38` after `FUN_00448b50` (written back, local→world); the 2nd pass of
    /// `body_step_player` recomputes it.
    pub car_30_34_38: [i32; 3],
    /// `car+0x8c/90/94`.
    pub w_8c_90_94: [i32; 3],
    /// The local velocity and rotation after `FUN_00448bf0`.
    pub local_24_b: i32,
    pub local_1c_b: i32,
    pub local_5c: i32,
    pub local_58: i32,
    /// `car+0x2524` (the initial rpm).
    pub car_2524: i32,
    /// `car+0x251b`, `0x25d0`, `0x20e4`, `0x2090`, `0x20dc`, `0x24f8` (l.772–796).
    pub car_251b: u8,
    pub car_25d0: i32,
    pub car_20e4: i32,
    pub car_2090: i32,
    pub car_20dc: i32,
    pub car_24f8: i32,
    /// `DAT_006c1a74`.
    pub dat_006c1a74: i32,
    /// `car+0x20d4` (l.823).
    pub car_20d4: i32,
    /// `car+0x2150` (byte, l.834), `car+0x2520`, `car+0x209c`, `car+0x2190`.
    pub car_2150: u8,
    pub car_2520: i32,
    pub car_209c: i32,
    pub car_2190: i32,
    /// `car+0x2120 + n*4` (ratios; index 0 = gear 0). Outside the table ⇒ 0.
    pub ratios_2120: &'a [i32],
    /// `car+0x2194`.
    pub car_2194: i32,
    /// `car+0x25d4` before.
    pub car_25d4: i32,
    /// `car+0x4b0` (i16, l.910).
    pub car_4b0: i16,
    /// `car+0x251a`, `0x2500`, `0x2519`, `0x2518`, `0x2504`, `0x2508`, `0x250c`, `0x25a0`.
    pub car_251a: u8,
    pub car_2500: i32,
    pub car_2519: u8,
    pub car_2518: u8,
    pub car_2504: i32,
    pub car_2508: i32,
    pub car_250c: i32,
    pub car_25a0: i32,
    /// `car+0x20d0`, `0x257c`, `0x2580`, `car+0xc`.
    pub car_20d0: i32,
    pub car_257c: i32,
    pub car_2580: i32,
    pub car_c: i32,
    /// `iVar22` = `sen(car+0x25b4)` (l.275–277).
    pub sen_25b4: i32,
    /// `iVar31` = `C+0x28`, `iVar25` = `A+0x28` (l.808–809).
    pub pos_c_28: i32,
    pub pos_a_28: i32,
    /// `wheel+0x134` e `wheel+0x24 − wheel+0x134`, `[C, D, A, B]` (l.811–819).
    pub wheel_134: [i32; 4],
    pub wheel_24_minus_134: [i32; 4],
}

/// Intermediate values (those [`crate::car_suspension_solver`] computes again).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Intermediate1190 {
    pub iva22: i32,
    pub iva23: i32,
    pub iva24: i32,
    pub iva29: i32,
    pub iva35: i32,
    pub iva46: i32,
    pub iva54: i32,
}

/// Everything this stage writes (`Option` = only written in some branches).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BodyOutputPlayer {
    /// `false` ⇒ `car+0x538 != 0`, nothing was done.
    pub executed: bool,
    pub sum: WheelSum,
    /// `car+0x530` after.
    pub car_530: i32,
    pub car_25e7: bool,
    /// `car+0x26cc/26d0`; `None` with 1 wheel in contact (not written).
    pub car_26cc: Option<i32>,
    pub car_26d0: Option<i32>,
    pub local_128: i32,
    pub local_130: i32,
    pub local_194: i32,
    /// `None` with no wheels in contact.
    pub local_18: Option<i32>,
    pub local_20_a: i32,
    /// The vertical push after the test `|f0| < 0x10 ⇒ 0`; 0 without contact.
    pub local_f0: i32,
    /// Heights `[C, D, A, B]` after adding the vertical push.
    pub slot_heights: [i32; 4],
    pub car_18_1c_20: [i32; 3],
    pub car_2570: i32,
    pub car_2600: i32,
    pub car_25e0: i32,
    pub car_2564: i32,
    pub car_2568: i32,
    pub car_256c: i32,
    /// Arguments of `FUN_00448b50` (already cleared if `|x| < 8`).
    pub vel_local_448b50: [i32; 3],
    /// `car+0x2624..2627`.
    pub car_2624_a_2627: [u8; 4],
    /// The power curve, and `car+0x259c = 0`.
    pub curve_iva32: i32,
    pub local_148: i32,
    pub car_25d0: i32,
    pub car_2520: i32,
    pub car_251d: bool,
    /// `car+0x262c = local_1c_b` (l.821).
    pub car_262c: i32,
    /// The vertical push per slot from the materials ([`location_adjustment_f0`]).
    pub material_f0: [i32; 4],
    /// `true` ⇒ the branch without load.
    pub without_load: bool,
    pub car_511: u8,
    pub car_2574_a_2580: Option<[i32; 4]>,
    pub car_25a4: Option<i32>,
    pub car_25a8: Option<i32>,
    pub car_4ac: Option<i32>,
    pub car_25d4: i32,
    pub car_2190: i32,
    /// The longitudinal velocity in the branch without load.
    pub local_214: Option<i32>,
    pub slices: Option<SliceOutput>,
    pub local_150: i32,
    pub local_154: i32,
    /// `None` if not computed.
    pub local_158: Option<i32>,
    pub intermediate: Option<Intermediate1190>,
    /// `true` ⇒ the next branch belongs to [`crate::car_suspension_solver`].
    pub outside_window: bool,
}

fn ratio(r: &[i32], i: i32) -> i32 {
    usize::try_from(i)
        .ok()
        .and_then(|i| r.get(i))
        .copied()
        .unwrap_or(0)
}

fn abs_sum(v: [i32; 3]) -> i32 {
    abs_c(v[0])
        .wrapping_add(abs_c(v[1]))
        .wrapping_add(abs_c(v[2]))
}

/// This stage of the body. See the module documentation.
pub fn new_player_body(e: &BodyInputPlayer) -> BodyOutputPlayer {
    let k = SolverConstants::FROM_GAME;
    let mut s = BodyOutputPlayer::default();
    if e.car_538 != 0 {
        return s;
    }
    s.executed = true;
    for i in 0..4 {
        s.material_f0[i] = location_adjustment_f0(e.idx_materials[i], e.table_4bcf80[i], e.car_262c);
    }

    // --- sum per wheel ---
    let i25 = e.car_78.wrapping_sub(e.iva35);
    let lim_f = e.car_20fc.wrapping_mul(0x80).wrapping_add(i25);
    let lim_t = e.car_2100.wrapping_mul(0x80).wrapping_add(i25);
    let sum = sum_per_wheel(
        e.slot_heights,
        lim_f,
        lim_t,
        e.sum_materials,
        e.car_262c,
        e.car_2108,
        e.car_25e8_25ec_25f0_25f4,
        e.car_2154,
    );
    s.sum = sum;
    s.car_530 = e.car_530.wrapping_add(sum.car_530);
    let n = sum.local_12c + sum.local_144;
    s.car_25e7 = e.car_2600 < n;
    let mut l128 = sum.local_128;
    let mut l130 = sum.local_130;
    let mut l20 = e.local_20_a;
    let mut alt = e.slot_heights;
    let mut car = e.car_18_1c_20;
    let idx = ((sum.local_12c * 9 + sum.local_144 * 3) as usize).min(8);
    let tab = e.table_21d0[idx];

    // --- l.679–743 ---
    let l194;
    if n == 0 {
        s.car_26cc = Some(0);
        s.car_26d0 = Some(0);
        l20 = l20.wrapping_sub(e.car_78).wrapping_add(e.iva35);
        car[1] = car[1].wrapping_sub(0x83);
        let v = vec_scale(e.car_a6_ac_b2, e.car_78);
        for i in 0..3 {
            car[i] = car[i].wrapping_sub(v[i]);
        }
        s.car_2570 = 0;
        l194 = l130;
    } else {
        match n {
            1 => {}
            2 | 4 => {
                let sh = if n == 2 { 1 } else { 2 };
                s.car_26cc = Some(sum.local_13c >> sh);
                s.car_26d0 = Some(sum.local_138 >> sh);
                l128 >>= sh;
                l130 >>= sh;
            }
            _ => {
                s.car_26cc = Some(magic_div(sum.local_13c, MAGIC_C6E8, 32));
                s.car_26d0 = Some(magic_div(sum.local_138, MAGIC_C6E8, 32));
                l130 = magic_div(l130, MAGIC_C6E8, 32);
                l128 = magic_div(l128, MAGIC_C6E8, 32);
            }
        }
        let mul = |a: i16, b: i32| i32::from(a).wrapping_mul(b) >> 12;
        l194 = mul(tab.f_21d0, l128)
            .wrapping_add(mul(tab.f_21d2, l130))
            .wrapping_add(mul(tab.f_21d4, i25))
            .wrapping_add(tab.f_21dc);
        let l18 = tab
            .f_21e0
            .wrapping_add(mul(tab.f_21d6, l128))
            .wrapping_add(mul(tab.f_21d8, l130))
            .wrapping_add(mul(tab.f_21da, i25));
        s.local_18 = Some(l18);
        l20 = l20.wrapping_add(l18).wrapping_sub(l130).wrapping_add(l128);
        let mut f0 = l194.wrapping_sub(l130);
        for a in alt.iter_mut() {
            *a = a.wrapping_add(f0);
        }
        if abs_c(f0) < 0x10 {
            f0 = 0;
        }
        s.local_f0 = f0;
        let v = vec_scale(e.car_a6_ac_b2, f0);
        for i in 0..3 {
            car[i] = car[i].wrapping_add(v[i]);
        }
        s.car_2570 = l18.wrapping_add(i25);
    }
    s.local_128 = l128;
    s.local_130 = l130;
    s.local_194 = l194;
    s.local_20_a = l20;
    s.slot_heights = alt;
    s.car_18_1c_20 = car;
    s.car_2600 = n;

    // --- l.745–770 ---
    s.car_25e0 = e.car_25e0;
    if n != 0 {
        if let Some(fl) = e.flag_4bcfc6 {
            let all = (0..4).all(|i| e.idx_materials[i] < 0 || fl[i] != 0);
            s.car_25e0 = if all { e.car_25e0.wrapping_add(1) } else { 0 };
        }
    }
    s.car_2564 = l194.wrapping_sub(l128);
    s.car_2568 = i25;
    s.car_256c = l194.wrapping_sub(tab.f_21e4);
    let mut l24a = e.local_24_a;
    let mut l1ca = e.local_1c_a;
    if abs_c(l24a) < 8 {
        l24a = 0;
    }
    if abs_c(l1ca) < 8 {
        l1ca = 0;
    }
    s.vel_local_448b50 = [l24a, l20, l1ca];
    for i in 0..4 {
        s.car_2624_a_2627[i] = e.idx_materials[i] as u8;
    }

    // --- engine curve and budget ---
    let mut l150 = e.car_2524;
    let iva32 = power_curve(e.car_251b, e.car_25d0, e.car_20e4, l150);
    s.curve_iva32 = iva32;
    let base = (0x1000i32.wrapping_sub(e.car_2090 >> 17)).wrapping_mul(e.car_20dc) >> 12;
    let mut l154 = (base.wrapping_mul(iva32) >> 12).wrapping_mul(e.car_24f8) >> 12;

    // --- l.821–875 ---
    s.car_262c = e.local_1c_b;
    let mut gear = e.car_2520;
    let mut c25d0 = e.car_25d0;
    let l148;
    if e.dat_006c1a74 < 1 {
        l148 = e.car_20d4.wrapping_mul(0x23).min(300);
        if c25d0 == 0 {
            if e.car_2150 != 0 {
                let g = gear;
                let mut f0 = g;
                if l150 < 0x2ef {
                    f0 = 1;
                } else if g > 1 {
                    let i38 = e
                        .car_20e4
                        .wrapping_sub(800)
                        .wrapping_mul(ratio(e.ratios_2120, g));
                    if ratio(e.ratios_2120, g - 1) < div_c(i38, l150) {
                        f0 = g - 1;
                    }
                }
                if e.car_209c <= l150
                    && g > 0
                    && g < 6
                    && ratio(e.ratios_2120, g + 1) > 100
                    && e.car_2190 < 0x97
                    && e.dat_006c1a74 < -10
                {
                    f0 = g + 1;
                }
                if f0 != g {
                    c25d0 = if f0 < g || g < 1 { 6 } else { -6 };
                    gear = f0;
                    s.car_251d = true;
                }
            }
        } else if c25d0 < 1 {
            c25d0 += 1;
        } else {
            c25d0 -= 1;
        }
    } else {
        l148 = 1000;
    }
    s.local_148 = l148;
    s.car_25d0 = c25d0;
    s.car_2520 = gear;

    let i28 = s.car_2570;
    let rg = ratio(e.ratios_2120, gear);
    let l1c = e.local_1c_b;
    s.car_2190 = e.car_2190;
    s.car_25d4 = e.car_25d4;
    let sum8c_ok = abs_sum(e.w_8c_90_94) < 0xc800 && abs_sum(e.car_30_34_38) < 0x55a4;

    if i28 < 1 {
        // --- no load ---
        s.without_load = true;
        s.car_2574_a_2580 = Some([0; 4]);
        s.car_511 = 0;
        if e.dat_006c1a74 < 1 {
            let u = div_c(l150.wrapping_shl(12), abs_c(rg)).wrapping_mul(0x40000);
            let a25a4 = magic_div(u, k.dat_0049c6e4, 0x2a);
            s.car_25a4 = Some(a25a4);
            let v = e.car_25a8_in;
            s.car_25a8 = Some(if v < 0x281 {
                if v < -0x280 {
                    v.wrapping_add(0x280)
                } else {
                    0
                }
            } else {
                v.wrapping_sub(0x280)
            });
            s.car_4ac = Some(a25a4.wrapping_mul(e.car_20d0) >> 12);
            if sum8c_ok && e.car_4b0 > 0 {
                s.car_25d4 = e.car_25d4.wrapping_add(1);
            }
        } else {
            s.car_25a4 = Some(0);
            s.car_25a8 = Some(0);
            s.car_4ac = Some(0);
        }
        s.local_214 = Some(l1c);
        s.local_150 = l150;
        s.local_154 = 0;
        return s;
    }

    // --- slices (composition) ---
    s.car_511 = 1;
    let fat = wheel_slices(&SliceInput {
        load_2570: i28,
        car_20fc: e.car_20fc,
        car_2100: e.car_2100,
        heights: [alt[2], alt[3], alt[0], alt[1]],
        car_2194: e.car_2194,
        local_24: e.local_24_b,
        car_2154: e.car_2154,
        car_2600: n,
        car_25d4: e.car_25d4,
        local_140: sum.local_140,
        w_8c_90_94: e.w_8c_90_94,
        car_30_34_38: e.car_30_34_38,
        car_251a: e.car_251a,
        car_2500: e.car_2500,
        car_25e8_25ec_25f0_25f4: e.car_25e8_25ec_25f0_25f4,
    });
    s.car_25d4 = fat.car_25d4;
    s.slices = Some(fat);

    // --- l.1070–1188 ---
    if e.car_2519 == 0 && e.dat_006c1a74 < 1 && e.car_2524 != 0x2ee {
        if e.car_2154 == 2 || e.car_2154 == 0 {
            l154 = 0;
        } else {
            let mut a4ac = 0;
            if e.car_2518 == 0 {
                let q = if gear == 0 {
                    div_c(
                        l150.wrapping_shl(12),
                        ratio(e.ratios_2120, 0).wrapping_neg(),
                    )
                } else {
                    div_c(l150.wrapping_shl(12), rg)
                };
                let m = magic_div(q.wrapping_mul(0x40000), k.dat_0049c6e4, 0x2a);
                let a25a4 = if gear == 0 { m.wrapping_neg() } else { m };
                s.car_25a4 = Some(a25a4);
                a4ac = a25a4.wrapping_mul(e.car_20d0) >> 12;
            } else {
                s.car_25a4 = Some(0);
            }
            let d20 = e.car_20d0;
            s.car_25a8 = Some(div_c(l1c.wrapping_shl(12), d20));
            let i22a = (e.sen_25b4.wrapping_mul(l1c) >> 12).wrapping_mul(e.pos_a_28);
            let i53 = e.pos_c_28.wrapping_sub(e.pos_a_28);
            let i29 = div_c(i22a, i53);
            let mut i22 = a4ac;
            let mut i54 = i22.wrapping_sub(l1c);
            let sum_24: i32 = e
                .wheel_24_minus_134
                .iter()
                .fold(0i32, |a, &b| a.wrapping_add(b));
            let sum_134: i32 = e.wheel_134.iter().fold(0i32, |a, &b| a.wrapping_add(b));
            let t = sum_24.wrapping_sub(sum_134) >> 2;
            let i23 = e
                .local_24_b
                .wrapping_neg()
                .wrapping_sub(i29)
                .wrapping_sub(t.wrapping_mul(e.local_58) >> 12);
            let i29n = i29.wrapping_mul(-0x1000);
            let i24 = e.local_5c.wrapping_neg();
            let mut i46 = 0;
            if e.car_2518 == 0 {
                let mut l158 = if e.car_251a == 0 {
                    e.car_25a0
                } else {
                    e.car_25a0.wrapping_add(
                        (e.car_2508.wrapping_mul(e.car_2504) >> 13).wrapping_mul(e.car_250c) >> 12,
                    )
                };
                let i16 = if i22 < 1 { l158.wrapping_neg() } else { l158 };
                i46 = i22.wrapping_mul(i54.wrapping_add(i16)) >> 12;
                s.car_2190 = e.car_2190 >> 2;
                if l154 < i46 {
                    i22 = i22.wrapping_sub(i54.wrapping_add(i16));
                    let root = fixed_sqrt(
                        (i22.wrapping_mul(i22) >> 12).wrapping_add(l154.wrapping_mul(4)),
                    );
                    let i52 = if gear == 0 {
                        i22.wrapping_neg().wrapping_sub(root)
                    } else {
                        root.wrapping_sub(i22)
                    };
                    i22 = i22.wrapping_add(i52 >> 1);
                    a4ac = i22;
                    i54 = div_c(i22.wrapping_mul(0x1000), d20);
                    s.car_25a4 = Some(i54);
                    l150 = (i54.wrapping_mul(0x708) >> 0x12).wrapping_mul(rg) >> 12;
                    if 0 < i22 {
                        l158 = l158.wrapping_neg();
                    }
                    l158 = (i52 >> 1).wrapping_add(l158);
                    if e.car_257c > 0 && e.car_2580 > 0 {
                        let mut v = e.car_257c.wrapping_add(e.car_2580).wrapping_mul(e.car_24f8);
                        let sh = k.dat_006c9554 - 0xc;
                        v = if sh < 0 {
                            v >> ((-sh) & 0x1f)
                        } else {
                            v.wrapping_shl((sh & 0x1f) as u32)
                        };
                        s.car_2190 = v;
                        l150 = l150.wrapping_add(v);
                    }
                } else if i46 < 0 {
                    if c25d0 == 0 {
                        l154 = 0;
                        l158 = i54;
                    } else {
                        i22 = i22.wrapping_sub(i54);
                        a4ac = i22;
                        let q = div_c(i22.wrapping_mul(0x1000), d20);
                        s.car_25a4 = Some(q);
                        l150 = (q.wrapping_mul(0x708) >> 0x12).wrapping_mul(rg) >> 12;
                        l154 = i46;
                        if 0 < i22 {
                            l158 = l158.wrapping_neg();
                        }
                    }
                } else {
                    l154 = 0;
                    l158 = i54;
                }
                s.local_158 = Some(l158);
            } else {
                s.outside_window = true;
            }
            s.car_4ac = Some(a4ac);
            s.intermediate = Some(Intermediate1190 {
                iva22: i22,
                iva23: i23,
                iva24: i24,
                iva29: i29n,
                iva35: e.car_c,
                iva46: i46,
                iva54: i54,
            });
        }
    } else {
        s.outside_window = true;
        // The branch without transmission: `car+0x25a8 = car+0x25a4 = car+0x4ac = 0`.
        s.car_25a8 = Some(0);
        s.car_25a4 = Some(0);
        s.car_4ac = Some(0);
    }
    s.local_150 = l150;
    s.local_154 = l154;
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car_wheel_regime::location_140_intermediate;

    const RATIOS: [i32; 3] = [-4096, 4096, 8192];

    fn base() -> BodyInputPlayer<'static> {
        BodyInputPlayer {
            slot_heights: [5000; 4],
            car_78: 100,
            car_20fc: 9,
            car_2100: 9,
            car_a6_ac_b2: [0x1000, 0, 0],
            car_20d0: 4096,
            car_2524: 2000,
            ratios_2120: &RATIOS,
            car_2194: 100_000,
            ..Default::default()
        }
    }

    #[test]
    fn car_538_does_not_execute() {
        let mut e = base();
        e.car_538 = 1;
        assert!(!new_player_body(&e).executed);
    }

    #[test]
    fn no_wheel_in_contact_2570_zero() {
        let e = base();
        let s = new_player_body(&e);
        assert!(s.executed && s.without_load);
        assert_eq!((s.car_2570, s.car_2600), (0, 0));
        assert_eq!((s.car_26cc, s.car_26d0), (Some(0), Some(0)));
        // 1c -= 0x83; 18 -= 100*0x1000>>12; local_20 = 0 - 100 + 0
        assert_eq!(s.car_18_1c_20, [-100, -0x83, 0]);
        assert_eq!(s.local_20_a, -100);
        assert_eq!((s.car_2564, s.car_2568, s.car_256c), (0, 100, 0));
        // (2000<<12)/4096 = 2000; *0x40000 = 524288000; /1800 = 291271
        assert_eq!(s.car_25a4, Some(291_271));
        assert_eq!(s.car_4ac, Some(291_271));
        assert_eq!((s.car_511, s.local_154), (0, 0));
        assert_eq!(s.car_25a8, Some(0));
    }

    #[test]
    fn materials_9_1_b_in_f0() {
        let mut e = base();
        e.car_262c = -0x1000;
        e.idx_materials = [9, 1, 0xb, 2];
        e.table_4bcf80 = [0x55; 4];
        let s = new_player_body(&e);
        assert_eq!(s.material_f0, [0x180, 0x180, 0x100, 0x55]);
        assert_eq!(s.car_2624_a_2627, [9, 1, 0xb, 2]);
    }

    fn two_of_front(mode: i32) -> BodyOutputPlayer {
        let mut e = base();
        e.slot_heights = [50, 60, 5000, 5000];
        e.car_20fc = 1;
        e.car_2100 = 1;
        e.car_2154 = mode;
        e.sum_materials[0] = SumMaterial {
            field_6c: 10,
            field_70: 0,
            field_84: 1,
        };
        e.sum_materials[1] = SumMaterial {
            field_6c: 20,
            field_70: 0,
            field_84: 2,
        };
        new_player_body(&e)
    }

    #[test]
    fn car_2154_0_1_2() {
        // local_13c = 30; 0 -> 30; 1 -> -30 + 30 = 0; 2 -> 0 + 30 = 30
        assert_eq!(two_of_front(0).sum.local_140, 30);
        assert_eq!(two_of_front(1).sum.local_140, 0);
        assert_eq!(two_of_front(2).sum.local_140, 30);
        assert_eq!(location_140_intermediate(1, 30), -30);
    }

    #[test]
    fn two_wheels_adjustment_is_load() {
        let s = two_of_front(1);
        assert_eq!((s.sum.local_12c, s.sum.local_144, s.car_2600), (2, 0, 2));
        assert_eq!((s.local_130, s.local_128, s.local_194), (55, 0, 0));
        assert_eq!(s.car_26cc, Some(15));
        assert_eq!(s.car_26d0, Some(1));
        assert_eq!(s.local_f0, -55);
        assert_eq!(s.slot_heights[..2], [-5, 5]);
        assert_eq!(s.car_18_1c_20, [-55, 0, 0]);
        // 2570 = local_18 (0) + i25 (100)
        assert_eq!(s.car_2570, 100);
        assert!(!s.without_load && s.slices.is_some() && s.car_511 == 1);
    }

    #[test]
    fn gear_swap_to_low() {
        let mut e = base();
        e.car_2150 = 1;
        e.car_2524 = 0x100; // < 0x2ef -> f0 = 1
        e.car_2520 = 2;
        let s = new_player_body(&e);
        assert_eq!((s.car_2520, s.car_25d0, s.car_251d), (1, 6, true));
        assert_eq!(s.local_148, 0);
    }

    #[test]
    fn limited_budget_and_free() {
        let mut e = base();
        e.slot_heights = [50, 60, 5000, 5000];
        e.car_20fc = 1;
        e.car_2100 = 1;
        e.car_2154 = 1;
        e.car_2520 = 1;
        e.car_20d0 = 4096;
        e.car_2524 = 200;
        e.pos_c_28 = 200;
        e.pos_a_28 = 100;
        let s = new_player_body(&e);
        assert_eq!(s.car_25a4, Some(0));
        assert_eq!(s.car_25a8, Some(0));
        // i54 = 29127; i46 = 29127*29127 >> 12 = 848382129 >> 12 = 207124
        let i = s.intermediate.unwrap();
        assert_eq!((i.iva46, i.iva54), (207_124, 0));
        assert_eq!((s.car_4ac, s.local_150, s.local_154), (Some(0), 0, 0));
        assert!(!s.outside_window);
        e.car_2154 = 0;
        let s0 = new_player_body(&e);
        assert_eq!((s0.local_154, s0.local_150), (0, 200));
        for adjustment in [0u8, 1, 2] {
            let mut f = e.clone();
            match adjustment {
                0 => f.car_2524 = 0x2ee,
                1 => f.car_2519 = 1,
                _ => f.dat_006c1a74 = 1,
            }
            let s1 = new_player_body(&f);
            assert!(s1.outside_window);
            assert_eq!(
                (s1.car_25a8, s1.car_25a4, s1.car_4ac),
                (Some(0), Some(0), Some(0)),
                "adjustment {adjustment}"
            );
        }
    }
}
