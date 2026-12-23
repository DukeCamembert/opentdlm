//! The body of the AI cars (`CarUpdateBodyAi`, `0x430760`), as pure functions over the car state
//! ([`CarAi`]).
//!
//! Starts after the wheel contacts (`car_contacts_ai`) and the pose:
//! - [`suspension_and_transmission`]: loads per wheel, vertical, power curve, gearbox,
//!   transmission;
//! - then the tyres by axle, the forces on the body, pitch and roll, damping and the closing.

use crate::car_step_closing::{rotate_to_location, rotate_to_world};
use crate::car_tire::{abs_c, div_c, vec_scale};
use crate::car_sim::magic_div;
use crate::car_suspension_solver::fixed_sqrt;
use crate::car_table_21d0::InputTable21D0;

/// `DAT_0049c644` (÷1800 with `>> 0x2a`).
pub const MAGIC_C644: u32 = 0x91A2_B3C5;
/// `DAT_0049c648` (÷3 with `>> 0x20`).
pub const MAGIC_C648: u32 = 0x5555_5556;
/// `DAT_0049c650` (÷6 with `>> 0x20`, then `>> 0xc`).
pub const MAGIC_C650: u32 = 0x2AAA_AAAB;

/// The columns of the surface table by material (`DAT_004bcf6c + mat·0x60`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Material {
    /// `+0x6c` (`0x4bcf6c`): the grip.
    pub a6c: i32,
    /// `+0x70` (`0x4bcf70`): what is added to `car+0x530`.
    pub a70: i32,
    /// `+0x84` (`0x4bcf84`).
    pub a84: i32,
}

/// The geometry of a wheel (`*(car+0x2768..0x2774)`): `+0x20/24/28` (i32) and `+0x134` (i16).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WheelAi {
    pub r20: i32,
    pub r24: i32,
    pub r28: i32,
    pub r134: i32,
}

/// The car fields `CarUpdateBodyAi` reads or writes (name = offset).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CarAi {
    pub c_08: i32,
    pub c_18: i32,
    pub c_1c: i32,
    pub c_20: i32,
    pub c_30_34_38: [i32; 3],
    pub c_78: i32,
    pub c_7c: i32,
    pub c_8c_90_94: [i32; 3],
    /// `car+0xa4..0xb4` (the matrix, 9 × i16).
    pub matrix: [i16; 9],
    pub c_4ac: i32,
    pub c_4b0: i16,
    pub c_511: u8,
    pub c_518: i32,
    pub c_520: i32,
    pub c_530: i32,
    pub c_2090: i32,
    pub c_209c: i32,
    pub c_20a0: u8,
    pub c_20c0: i32,
    pub c_20d0: i32,
    pub c_20d4: i32,
    pub c_20dc: i32,
    pub c_20e0: i32,
    pub c_20e4: i32,
    pub c_20e8: i32,
    pub c_20fc: i32,
    pub c_2100: i32,
    pub c_2108: u32,
    pub c_2114: i32,
    /// `car+0x211c + i·4` for `i = 0..=7` (`+0x2120 + n·4` is `rel[n + 1]`).
    pub c_211c: [i32; 8],
    pub c_2154: i32,
    pub c_2160: i32,
    pub c_2164: i32,
    pub c_2178: i32,
    pub c_217c: i32,
    pub c_2190: i32,
    pub c_2194: i32,
    /// `car+0x21d0`: 9 entries of `0x18`.
    pub table_21d0: [InputTable21D0; 9],
    pub c_24f8: i32,
    pub c_2504: i32,
    pub c_2508: i32,
    pub c_2518: u8,
    pub c_2519: u8,
    pub c_251a: u8,
    pub c_251b: u8,
    pub c_2520: i32,
    pub c_2524: i32,
    pub c_2528: i32,
    pub c_252c: i32,
    pub c_2560: i32,
    pub c_2564: i32,
    pub c_2568: i32,
    pub c_256c: i32,
    pub c_2570: i32,
    pub c_2574_a_2580: [i32; 4],
    pub c_259c: i32,
    pub c_2598: i32,
    pub c_25a0: i32,
    pub c_25a4: i32,
    pub c_25a8: i32,
    pub c_25b4: i32,
    pub c_25d0: i32,
    pub c_25d4: i32,
    pub c_25e5: u8,
    pub c_25e7: bool,
    pub c_25e8_25ec_25f0_25f4: [i32; 4],
    pub c_2600: i32,
    pub c_2624_a_2627: [u8; 4],
    pub c_262c: i32,
    pub c_2630: i32,
    /// `car+0x263c/2640/2644/2648`: the slip accumulators.
    pub c_263c_a_2648: [i32; 4],
    pub c_26c4: i32,
    pub c_26c8: i32,
    pub c_26cc: i32,
    pub c_26d0: i32,
    pub c_26ec: i32,
    pub c_26f0: i32,
    pub c_272c: i32,
    pub c_2730: i32,
    /// The 4 tyre blocks `+0x26e8/2708/2728/2748` (`crate::wheel_car_tire`), rewritten by
    /// `CarUpdateWheelsSimple` before the body.
    pub tires: [[i32; 8]; 4],
}

impl CarAi {
    /// `car+0x2120 + n·4` (`n` = the gear): `c_211c[n + 1]`; outside the table ⇒ 0.
    pub fn rel_2120(&self, n: i32) -> i32 {
        usize::try_from(n + 1)
            .ok()
            .and_then(|i| self.c_211c.get(i))
            .copied()
            .unwrap_or(0)
    }
    /// `car+0x211c + n·4`.
    pub fn rel_211c(&self, n: i32) -> i32 {
        usize::try_from(n)
            .ok()
            .and_then(|i| self.c_211c.get(i))
            .copied()
            .unwrap_or(0)
    }
    /// `car+0x2124 + n·4`.
    pub fn rel_2124(&self, n: i32) -> i32 {
        self.rel_2120(n + 1)
    }
}

/// What comes from the contacts, and the globals read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputAi {
    /// The wheel heights (`+0x2780`, `+0x2778`, `+0x2790`, `+0x2788`; bits `1, 2, 4, 8`).
    pub heights: [i32; 4],
    /// The material under each wheel.
    pub materials: [i32; 4],
    /// The local `y` of gravity, `Mᵀ·(0, −0x83, 0)`.
    pub gravity_y: i32,
    /// The local velocity with gravity added in `x`/`z`.
    pub vel_local: [i32; 3],
    /// The wheels `*(car+0x2768)`, `0x276c`, `0x2770`, `0x2774`.
    pub wheels: [WheelAi; 4],
    /// `sin(car+0x25b4 & 0xfff)` (table `DAT_004b619a`).
    pub sen_25b4: i32,
    /// `DAT_006c1a74` (the start countdown: `< 1` after the green) and `DAT_006ea98c`.
    pub dat_6c1a74: i32,
    pub dat_6ea98c: i32,
}

/// The intermediate values passed to the next stage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Local {
    /// The wheel heights after the sums.
    pub heights: [i32; 4],
    pub local_15c: u32,
    pub local_150: i32,
    pub local_16c: i32,
    pub local_1ac: i32,
    pub local_1b0: i32,
    /// `iVar13`/`iVar19` = `car+0x25f0`/`0x25f4` (l.504–505).
    pub ivar13: i32,
    pub ivar19: i32,
    /// `iVar28 = car+0x78`, `iVar22 = iVar28 − iVar48` (l.506–507).
    pub ivar28: i32,
    pub ivar22: i32,
    pub local_24: i32,
    pub local_20: i32,
    pub local_1c: i32,
    pub local_1cc: i32,
    pub local_58: i32,
    pub local_54: i32,
    pub local_50: i32,
    pub local_f0: i32,
    pub local_e8: i32,
    pub local_174: i32,
    pub local_178: i32,
    /// The engine force from the curve.
    pub engine_force: i32,
    pub local_1c8: i32,
    /// The summed heights of each axle.
    pub local_1bc: i32,
    pub sum_46: i32,
    /// The ratios between the axles (Q12).
    pub ratio_37: i32,
    pub ratio_45: i32,
    pub local_5c: i32,
    pub local_64: i32,
    pub local_68: i32,
    pub local_6c: i32,
    /// `true` ⇒ branch `car+0x2570 < 1` (no load).
    pub without_load: bool,
    /// The last value of the shared local: the gear `car+0x2520` or the lateral force of the branch
    /// without transmission.
    pub ivar42: i32,
    /// The lateral force and the wheelbase `C+0x28 − A+0x28`.
    pub lateral_force: i32,
    pub between_axes: i32,
}

/// `|v|` summed over the 3 components.
fn abs_sum(v: [i32; 3]) -> i32 {
    abs_c(v[0])
        .wrapping_add(abs_c(v[1]))
        .wrapping_add(abs_c(v[2]))
}

/// `(x << 0xc) / y · 0x40000` through `0x49c644` (`>> 0x2a`): `+0x25a4` of the gear.
fn target_25a4(local_174: i32, rel: i32) -> i32 {
    let u = div_c(local_174.wrapping_shl(12), rel).wrapping_mul(0x40000);
    magic_div(u, MAGIC_C644, 0x2a)
}

/// Returns `None` with `car+0x538 != 0` (nothing runs). `materials` is the table `DAT_004bcf6c..`
/// by material.
pub fn suspension_and_transmission(
    c: &mut CarAi,
    e: &InputAi,
    car_538: u8,
    materials: &[Material],
) -> Option<Local> {
    if car_538 != 0 {
        return None;
    }
    let mat = |i: i32| -> Material {
        usize::try_from(i)
            .ok()
            .and_then(|i| materials.get(i))
            .copied()
            .unwrap_or_default()
    };
    let mut l = Local {
        heights: e.heights,
        local_24: e.vel_local[0],
        local_20: e.vel_local[1],
        local_1c: e.vel_local[2],
        ..Default::default()
    };
    // l.502–508.
    l.local_1ac = c.c_25e8_25ec_25f0_25f4[0];
    l.local_1b0 = c.c_25e8_25ec_25f0_25f4[1];
    l.ivar13 = c.c_25e8_25ec_25f0_25f4[2];
    l.ivar19 = c.c_25e8_25ec_25f0_25f4[3];
    l.ivar28 = c.c_78;
    l.ivar22 = l.ivar28.wrapping_sub(e.gravity_y);
    let threshold_front = c.c_20fc.wrapping_mul(0x80).wrapping_add(l.ivar22);
    // Wheels `1` and `2`.
    let (mut l164, mut l160, mut l144, mut l158) = (0i32, 0i32, 0i32, 0i32);
    let mut l15c = 0u32;
    let mut l150 = 0i32;
    if l.heights[0] < threshold_front {
        let m = mat(e.materials[0]);
        l164 = m.a6c;
        l160 = m.a84;
        c.c_530 = c.c_530.wrapping_add(m.a70);
        l144 = if c.c_2108 & 1 == 0 { 0 } else { l.local_1ac };
        l15c = 1;
        l158 = l.heights[0];
        l150 = 1;
    }
    if l.heights[1] < threshold_front {
        let m = mat(e.materials[1]);
        l164 = l164.wrapping_add(m.a6c);
        l160 = l160.wrapping_add(m.a84);
        c.c_530 = c.c_530.wrapping_add(m.a70);
        l15c |= 2;
        if c.c_2108 & 2 != 0 {
            l144 = l144.wrapping_add(l.local_1b0);
        }
        l158 = l158.wrapping_add(l.heights[1]);
        l150 += 1;
    }
    // l.542–551.
    let mut l168 = match c.c_2154 {
        2 => 0,
        0 => l164,
        _ => l164.wrapping_neg(),
    };
    // Wheels `4` and `8`.
    let threshold_behind = c.c_2100.wrapping_mul(0x80).wrapping_add(l.ivar22);
    let mut l16c = 0i32;
    if l.heights[2] < threshold_behind {
        let m = mat(e.materials[2]);
        l164 = l164.wrapping_add(m.a6c);
        l160 = l160.wrapping_add(m.a84);
        c.c_530 = c.c_530.wrapping_add(m.a70);
        l15c |= 4;
        if c.c_2108 & 4 != 0 {
            l144 = l144.wrapping_add(l.ivar13);
        }
        l158 = l158.wrapping_add(l.heights[2]);
        l16c = 1;
    }
    if l.heights[3] < threshold_behind {
        let m = mat(e.materials[3]);
        l164 = l164.wrapping_add(m.a6c);
        l160 = l160.wrapping_add(m.a84);
        c.c_530 = c.c_530.wrapping_add(m.a70);
        l15c |= 8;
        if c.c_2108 & 8 != 0 {
            l144 = l144.wrapping_add(l.ivar19);
        }
        l158 = l158.wrapping_add(l.heights[3]);
        l16c += 1;
    }
    if c.c_2154 != 0 {
        l168 = l168.wrapping_add(l164);
    }
    let _ = l168;
                  // l.583–656.
    let wheels = l150 + l16c;
    c.c_25e7 = c.c_2600 < wheels;
    let local_1b8;
    if wheels == 0 {
        c.c_26cc = 0;
        c.c_26d0 = 0;
        l.local_20 = l
            .local_20
            .wrapping_sub(l.ivar28)
            .wrapping_add(e.gravity_y);
        c.c_1c = c.c_1c.wrapping_sub(0x83);
        let d = vec_scale(
            [c.matrix[1] as i32, c.matrix[4] as i32, c.matrix[7] as i32],
            l.ivar28,
        );
        c.c_18 = c.c_18.wrapping_sub(d[0]);
        c.c_1c = c.c_1c.wrapping_sub(d[1]);
        c.c_20 = c.c_20.wrapping_sub(d[2]);
        c.c_2570 = 0;
        local_1b8 = l158;
    } else {
        match wheels {
            1 => {}
            2 => {
                c.c_26cc = l164 >> 1;
                c.c_26d0 = l160 >> 1;
                l144 >>= 1;
                l158 >>= 1;
            }
            4 => {
                c.c_26cc = l164 >> 2;
                c.c_26d0 = l160 >> 2;
                l144 >>= 2;
                l158 >>= 2;
            }
            _ => {
                c.c_26cc = magic_div(l164, MAGIC_C648, 0x20);
                c.c_26d0 = magic_div(l160, MAGIC_C648, 0x20);
                l158 = magic_div(l158, MAGIC_C648, 0x20);
                l144 = magic_div(l144, MAGIC_C648, 0x20);
            }
        }
        let t = c.table_21d0[(l150 * 3 + l16c).clamp(0, 8) as usize];
        let m = |k: i16, v: i32| (k as i32).wrapping_mul(v) >> 12;
        local_1b8 = m(t.f_21d0, l144)
            .wrapping_add(m(t.f_21d2, l158))
            .wrapping_add(m(t.f_21d4, l.ivar22))
            .wrapping_add(t.f_21dc);
        let u20 = t
            .f_21e0
            .wrapping_add(m(t.f_21d6, l144))
            .wrapping_add(m(t.f_21d8, l158))
            .wrapping_add(m(t.f_21da, l.ivar22));
        l.local_20 = l
            .local_20
            .wrapping_add(u20)
            .wrapping_sub(l158)
            .wrapping_add(l144);
        let mut f8 = local_1b8.wrapping_sub(l158);
        for a in &mut l.heights {
            *a = a.wrapping_add(f8);
        }
        // The vertical displacement, only with `car+0x20c0 < 0x10`.
        if c.c_20c0 < 0x10 {
            if abs_c(f8) < 0x10 {
                f8 = 0;
            }
            let d = vec_scale(
                [c.matrix[1] as i32, c.matrix[4] as i32, c.matrix[7] as i32],
                f8,
            );
            c.c_18 = c.c_18.wrapping_add(d[0]);
            c.c_1c = c.c_1c.wrapping_add(d[1]);
            c.c_20 = c.c_20.wrapping_add(d[2]);
        }
        c.c_2570 = u20.wrapping_add(l.ivar22);
    }
    let idx = (l150 * 3 + l16c).clamp(0, 8) as usize;
    c.c_2600 = wheels;
    c.c_2564 = local_1b8.wrapping_sub(l144);
    c.c_2568 = l.ivar22;
    c.c_256c = local_1b8.wrapping_sub(c.table_21d0[idx].f_21e4);
    // l.658–665.
    if abs_c(l.local_24) < 8 {
        l.local_24 = 0;
    }
    if abs_c(l.local_1c) < 8 {
        l.local_1c = 0;
    }
    c.c_30_34_38 = rotate_to_world(&c.matrix, [l.local_24, l.local_20, l.local_1c]);
    // l.666–669.
    for (k, m) in e.materials.iter().enumerate() {
        c.c_2624_a_2627[k] = *m as u8;
    }
    // The power curve.
    l.local_174 = c.c_2524;
    let curve = if c.c_251b == 0 && c.c_25d0 == 0 {
        let peak = c.c_20e4;
        let r = l.local_174;
        let inv = || {
            if peak == 0 {
                0
            } else {
                // `(int)(0x1000000 / (longlong)peak) + ((int)(0x1000000 % peak) >> 0x1f)`
                (0x0100_0000i64 / i64::from(peak)) as i32
                    + (((0x0100_0000i64 % i64::from(peak)) as i32) >> 31)
            }
        };
        if r < peak {
            let v = inv().wrapping_mul(r) >> 12;
            v.wrapping_mul(v) >> 12
        } else if r < peak.wrapping_add(500) {
            0x1000
        } else {
            let v =
                inv().wrapping_mul(peak.wrapping_mul(2).wrapping_sub(r).wrapping_add(500)) >> 12;
            let v = v.wrapping_mul(v) >> 12;
            v.max(100)
        }
    } else {
        0
    };
    l.engine_force = (curve.wrapping_mul(c.c_20dc) >> 12).wrapping_mul(c.c_24f8) >> 12;
    c.c_259c = 0;
    // l.700–717.
    let w = rotate_to_location(&c.matrix, c.c_8c_90_94);
    l.local_58 = w[0];
    l.local_54 = w[1];
    l.local_50 = w[2];
    let v = rotate_to_location(&c.matrix, c.c_30_34_38);
    l.local_24 = v[0];
    l.local_20 = v[1];
    l.local_1c = v[2];
    c.c_262c = l.local_1c;
    let mut ivar46 = c.c_2570;
    l.local_1c8 = c.c_20d4.wrapping_mul(0x23).min(300);
    let started = e.dat_6c1a74 < 1 || e.dat_6ea98c == 5;
    // The gearbox.
    if started {
        let n = c.c_25d0;
        if n == 0 {
            let m = c.c_2520;
            let mut new = if l.local_174 < 0x2ef {
                1
            } else {
                let mut x = m;
                if m > 1 {
                    let v = c.c_20e4.wrapping_sub(500).wrapping_mul(c.rel_2120(m));
                    if c.rel_211c(m) < div_c(v, l.local_174) {
                        x = m - 1;
                    }
                }
                x
            };
            if c.c_209c < l.local_174 && 0 < m && m < 6 && 100 < c.rel_2124(m) && c.c_2190 < 0x15f {
                new = m + 1;
            }
            if new != m {
                c.c_25d0 = if new < m || m < 1 { 6 } else { -6 };
                c.c_2520 = new;
            }
        } else if n < 1 {
            c.c_25d0 = n + 1;
        } else {
            c.c_25d0 = n - 1;
        }
    }
    // l.762–1085.
    if ivar46 < 1 {
        l.without_load = true;
        c.c_2574_a_2580 = [0; 4];
        if started {
            let t = target_25a4(l.local_174, c.rel_2120(c.c_2520));
            c.c_25a4 = t;
            let a8 = c.c_25a8;
            c.c_25a8 = if a8 >= 0x281 {
                a8 - 0x280
            } else if a8 < -0x280 {
                a8 + 0x280
            } else {
                0
            };
            c.c_4ac = t.wrapping_mul(c.c_20d0) >> 12;
            if abs_sum(c.c_8c_90_94) < 0xc800 && abs_sum(c.c_30_34_38) < 0x55a4 && c.c_4b0 > 0 {
                c.c_25d4 += 1;
            }
        } else {
            c.c_25a4 = 0;
            c.c_25a8 = 0;
            c.c_4ac = 0;
        }
        l.local_f0 = 0;
        l.local_e8 = 0;
        l.local_1cc = l.local_1c;
        l.local_178 = l.engine_force;
        return Some(Local {
            local_15c: l15c,
            local_150: l150,
            local_16c: l16c,
            sum_46: ivar46,
            ..l
        });
    }
    c.c_511 = 1;
    // The load shares.
    let f = c.c_20fc.wrapping_mul(0x80);
    let slice = |lim: i32, h: i32| if lim < h { 0 } else { lim.wrapping_sub(h) };
    let mut l170 = slice(f, l.heights[0]);
    let mut i37 = slice(f, l.heights[1]);
    let t = c.c_2100.wrapping_mul(0x80);
    let i45 = slice(t, l.heights[2]);
    let i47 = slice(t, l.heights[3]);
    let i36 = l170.wrapping_add(i37).wrapping_add(i45);
    let (sum, overflowed) = i36.overflowing_add(i47);
    let (mut l1bc, mut i36b);
    if sum == 0 || overflowed != (sum < 0) {
        // The sum is ≤ 0.
        l1bc = (ivar46 >> 2) + 1;
        ivar46 = l1bc;
        i36b = l1bc;
        l170 = l1bc;
    } else if ivar46 < 0x40000 {
        let k = div_c(ivar46.wrapping_shl(12), sum);
        l1bc = (i37.wrapping_mul(k) >> 12) + 1;
        ivar46 = (i45.wrapping_mul(k) >> 12) + 1;
        i36b = (k.wrapping_mul(i47) >> 12) + 1;
        l170 = (l170.wrapping_mul(k) >> 12) + 1;
    } else {
        let d = (sum >> 12).max(1);
        let k = div_c(ivar46, d);
        l1bc = (i37 >> 12).wrapping_mul(k) + 1;
        ivar46 = (i45 >> 12).wrapping_mul(k) + 1;
        i36b = (i47 >> 12).wrapping_mul(k) + 1;
        l170 = (l170 >> 12).wrapping_mul(k) + 1;
    }
    l170 = l170.max(0);
    l1bc = l1bc.max(0);
    ivar46 = ivar46.max(0);
    i36b = i36b.max(0);
    // l.870–893.
    let cap = c.c_2194;
    l170 = l170.min(cap);
    l1bc = l1bc.min(cap);
    ivar46 = ivar46.min(cap);
    i37 = if i36b <= cap { i36b } else { cap };
    ivar46 = ivar46.wrapping_add(i37);
    l1bc = l170.wrapping_add(l1bc);
    let mut total = ivar46.wrapping_add(l1bc);
    if total == 0 {
        l1bc = 1;
        total = 1;
    }
    c.c_26c4 = l1bc;
    c.c_26c8 = ivar46;
    l.ratio_37 = div_c(ivar46.wrapping_mul(0x1000), total);
    l.ratio_45 = 0x1000 - l.ratio_37;
    c.c_2630 = l.local_24;
    // l.895–912.
    let m2154 = c.c_2154;
    if (m2154 == 0 && l1bc < 1) || (m2154 == 1 && ivar46 < 1) || l168 == 0 {
        if abs_sum(c.c_8c_90_94) < 0xc800 && abs_sum(c.c_30_34_38) < 0x55a4 {
            c.c_25d4 += 1;
        }
    } else if 2 < c.c_2600 && 1 < c.c_25d4 {
        c.c_25d4 -= 2;
    }
    l.local_1bc = l1bc;
    l.sum_46 = ivar46;
    // Wheels `C` (`0x2768`), `D` (`0x276c`), `A` (`0x2770`), `B` (`0x2774`).
    let [rc, rd, ra, rb] = e.wheels;
    let s8 = rc.r134;
    let i33 = rc.r24.wrapping_sub(s8);
    let i34 = rd.r134;
    let i23 = rd.r24.wrapping_sub(i34);
    let i24 = ra.r134;
    let i35 = ra.r24.wrapping_sub(i24);
    let i25 = rb.r134;
    let i44 = rb.r24.wrapping_sub(i25);
    let (i28, i22) = (rc.r28, ra.r28);
    let arm = s8
        .wrapping_neg()
        .wrapping_add(i33)
        .wrapping_sub(i34)
        .wrapping_add(i23)
        .wrapping_sub(i24)
        .wrapping_add(i35)
        .wrapping_sub(i25)
        .wrapping_add(i44)
        >> 2;
    // l.913–1085.
    if c.c_2519 == 0 && started && c.c_2524 != 0x2ee {
        if m2154 == 2 || m2154 == 0 {
            l.local_178 = 0;
        } else {
            let i23b = arm.wrapping_mul(l.local_50);
            transmission(c, &mut l, e.sen_25b4, i23b, i28, i22);
        }
    } else {
        c.c_25a8 = 0;
        c.c_25a4 = 0;
        c.c_4ac = 0;
        without_transmission(c, &mut l, e.sen_25b4, arm, i28, i22);
    }
    Some(Local {
        local_15c: l15c,
        local_150: l150,
        local_16c: l16c,
        ..l
    })
}

/// The branch with the transmission engaged.
fn transmission(c: &mut CarAi, l: &mut Local, sen_25b4: i32, i23: i32, i28: i32, i22: i32) {
    if c.c_2518 == 0 {
        let t = target_25a4(l.local_174, c.rel_2120(c.c_2520));
        c.c_25a4 = t;
        c.c_4ac = t.wrapping_mul(c.c_20d0) >> 12;
    } else {
        c.c_4ac = 0;
        c.c_25a4 = 0;
    }
    c.c_25a8 = div_c(l.local_1c.wrapping_shl(12), c.c_20d0);
    // l.941–949.
    let i25 = (sen_25b4.wrapping_mul(l.local_1c) >> 12).wrapping_mul(i22);
    let i48 = i28.wrapping_sub(i22);
    let i47 = div_c(i25, i48);
    l.lateral_force = i47;
    l.between_axes = i48;
    let i34 = l.local_24.wrapping_neg();
    let mut i25 = c.c_4ac;
    l.local_6c = i25.wrapping_sub(l.local_1c);
    let i43 = i47.wrapping_mul(-0x1000);
    let i36 = l.local_54.wrapping_neg();
    let i24 = c.c_08;
    let force = l.engine_force;
    l.ivar42 = force;
    let ivar25_end;
    if c.c_2518 == 0 {
        // l.951–1011.
        if c.c_251a != 0 {
            l.local_6c = l
                .local_6c
                .wrapping_add(c.c_2508.wrapping_mul(c.c_2504) >> 13);
        }
        let i29 = if i25 < 1 {
            c.c_25a0.wrapping_neg()
        } else {
            c.c_25a0
        };
        l.local_178 = i25.wrapping_mul(i29.wrapping_add(l.local_6c)) >> 12;
        c.c_2190 >>= 2;
        if force < l.local_178 {
            i25 = i25.wrapping_sub(i29.wrapping_add(l.local_6c));
            let mut i44 =
                fixed_sqrt((i25.wrapping_mul(i25) >> 12).wrapping_add(force.wrapping_mul(4)));
            i44 = if c.c_2520 == 0 {
                i25.wrapping_neg().wrapping_sub(i44)
            } else {
                i44.wrapping_sub(i25)
            };
            i44 >>= 1;
            i25 = i25.wrapping_add(i44);
            c.c_4ac = i25;
            let t = div_c(i25.wrapping_mul(0x1000), c.c_20d0);
            c.c_25a4 = t;
            l.local_174 = (t.wrapping_mul(0x708) >> 0x12).wrapping_mul(c.rel_2120(c.c_2520)) >> 12;
            let [_, _, a7c, a80] = c.c_2574_a_2580;
            if 0 < a7c && 0 < a80 {
                let v = a7c.wrapping_add(a80).wrapping_mul(c.c_24f8) >> 9;
                c.c_2190 = v;
                l.local_174 = l.local_174.wrapping_add(v);
            }
            l.local_6c = if i25 < 0 {
                i44.wrapping_add(c.c_25a0)
            } else {
                i44.wrapping_sub(c.c_25a0)
            };
            l.local_178 = force;
        } else if l.local_178 < 0 {
            if c.c_25d0 == 0 {
                l.local_178 = 0;
            } else {
                let d = i25.wrapping_sub(l.local_6c);
                c.c_4ac = d;
                let t = div_c(d.wrapping_mul(0x1000), c.c_20d0);
                c.c_25a4 = t;
                l.local_174 =
                    (t.wrapping_mul(0x708) >> 0x12).wrapping_mul(c.rel_2120(c.c_2520)) >> 12;
                l.local_6c = 0;
            }
        } else {
            l.local_178 = 0;
        }
        // l.1012–1028.
        let (v, gear) = pass_rpm(c, l.local_174, l.local_1c8);
        if let Some(m) = gear {
            l.ivar42 = m;
        }
        ivar25_end = v;
    } else {
        l.local_178 = 0;
        ivar25_end = l.local_174;
    }
    // l.1034–1043.
    if ivar25_end < 0x2ee && c.c_25e5 == 0 {
        l.local_174 = 0x2ee;
    } else {
        l.local_174 = ivar25_end;
        if c.c_20e0 < ivar25_end {
            c.c_25d0 = 8;
            l.local_174 = c.c_20e0;
        }
    }
    // l.1044–1061.
    let s = i34.wrapping_sub(i47).wrapping_sub(i23 >> 12);
    l.local_64 = l.ratio_37.wrapping_mul(s) >> 12;
    l.local_5c = l.ratio_45.wrapping_mul(s) >> 12;
    if l.local_1bc < 1 {
        l.local_68 = 0;
        l.local_5c = 0;
    } else if c.c_251a == 0 {
        l.local_68 = 0;
    } else {
        l.local_68 = (c.c_2508.wrapping_mul(c.c_2504) >> 12).wrapping_neg();
    }
    let k = i36
        .wrapping_sub(div_c(i43, i22.wrapping_neg()))
        .wrapping_mul(i24)
        >> 6;
    let t = l
        .local_5c
        .wrapping_mul(i28)
        .wrapping_add(k)
        .wrapping_add(l.local_64.wrapping_mul(i22));
    let t = div_c(t, i48);
    l.local_64 = l.local_64.wrapping_add(t);
    l.local_5c = l.local_5c.wrapping_sub(t);
}

/// The branch without transmission (the caller sets `car+0x25a8/25a4/4ac = 0`).
fn without_transmission(c: &mut CarAi, l: &mut Local, sen_25b4: i32, arm: i32, i28: i32, i22: i32) {
    let i42 = (sen_25b4.wrapping_mul(l.local_1c) >> 12).wrapping_mul(i22);
    let i47 = i28.wrapping_sub(i22);
    let i42 = div_c(i42, i47);
    l.ivar42 = i42;
    l.lateral_force = i42;
    l.between_axes = i47;
    let l14 = l.local_1c.wrapping_neg();
    let i36 = i42.wrapping_mul(-0x1000);
    let l18 = l
        .local_54
        .wrapping_neg()
        .wrapping_sub(div_c(i36, i22.wrapping_neg()))
        .wrapping_mul(c.c_08)
        >> 6;
    let s = l
        .local_24
        .wrapping_neg()
        .wrapping_sub(i42)
        .wrapping_sub(arm.wrapping_mul(l.local_50) >> 12);
    l.local_64 = l.ratio_37.wrapping_mul(s) >> 12;
    l.local_5c = l.ratio_45.wrapping_mul(s) >> 12;
    l.local_6c = l.ratio_37.wrapping_mul(l14) >> 12;
    l.local_68 = l.ratio_45.wrapping_mul(l14) >> 12;
    let t = l18
        .wrapping_add(i28.wrapping_mul(l.local_5c))
        .wrapping_add(i22.wrapping_mul(l.local_64));
    let t = div_c(t, i47);
    l.local_64 = l.local_64.wrapping_add(t);
    l.local_5c = l.local_5c.wrapping_sub(t);
    l.local_178 = 0;
}

/// At the start of the body, before the contacts, `car+0x530` and the accumulators
/// `+0x263c..0x2648` go back to 0.
pub fn zero_in_start(c: &mut CarAi) {
    c.c_530 = 0;
    c.c_263c_a_2648 = [0; 4];
}

/// `FUN_00494cd0((double)(f32)x · 0.625f)`: rounds down.
pub fn floor_0625(x: i32) -> i32 {
    f64::from(x as f32 * 0.625f32).floor() as i32
}

/// One tyre axle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AxisAi {
    /// `car+0x272c` / `0x26ec`.
    pub grip: i32,
    /// `car+0x2730` / `0x26f0`, `car+0x2164` / `0x2160`, `car+0x217c` / `0x2178`.
    pub base_70: i32,
    pub base_74: i32,
    pub base_78: i32,
    /// `4bcf6c` and `4bcf84` summed over the two wheels.
    pub a6c: i32,
    pub a84: i32,
    /// The load share of the axle.
    pub slice: i32,
}

/// What an axle returns: the limited longitudinal and lateral forces, the excess, the slip for the
/// accumulators and the wear increment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AxisOutput {
    pub longitudinal: i32,
    pub lateral: i32,
    /// `local_188` / `local_1a0`.
    pub excess: i32,
    pub slip: i32,
    pub inc_259c: i32,
    /// `false` ⇒ share or grip `< 1`: the axle did not run (forces 0, excess 1).
    pub ran: bool,
}

/// One axle. `divider` is the rear share for both axles: the original also divides the front one by
/// it.
pub fn axis(x: &AxisAi, divider: i32, v: i32, longitudinal: i32, lateral: i32) -> AxisOutput {
    let stopped = AxisOutput {
        excess: 1,
        ..Default::default()
    };
    if x.slice < 1 {
        return stopped;
    }
    let ader = x.a6c.wrapping_mul(x.grip) >> 12;
    if ader < 1 {
        return stopped;
    }
    let lim = ader.wrapping_mul(x.slice) >> 12;
    let (l70, mut l18c);
    if v == 0 {
        l70 = 0;
        l18c = longitudinal;
    } else {
        let a = abs_c(lateral);
        let (b70, b74) = if a < lim {
            (
                x.base_70
                    .wrapping_add(div_c(x.base_70.wrapping_mul(a), lim)),
                x.base_74
                    .wrapping_add(div_c(a.wrapping_mul(x.base_74), lim)),
            )
        } else {
            (x.base_70.wrapping_mul(2), x.base_74.wrapping_mul(2))
        };
        let s = x.a84.wrapping_mul(v) >> 0xe;
        let [a70, a78, a74] = vec_scale([b70, x.base_78, b74], s);
        l70 = a70;
        let i25 = div_c(a74.wrapping_shl(12), divider).wrapping_add(0x1000);
        let u26 = div_c(
            abs_c(longitudinal).wrapping_add(a78).wrapping_mul(0x1000),
            i25,
        );
        let i44 = div_c(a70.wrapping_shl(12), divider).wrapping_add(0x1000);
        let u27 = div_c(longitudinal.wrapping_shl(12), i44);
        l18c = u27;
        if -1 < u26 && u26 < abs_c(u27) {
            l18c = u26;
            if u27 < 1 {
                l18c = u26.wrapping_neg();
            }
        }
    }
    // The friction box.
    let mut exc;
    if lim < l18c {
        exc = abs_c(l18c.wrapping_sub(lim));
        l18c = lim;
    } else if l18c.wrapping_neg() == lim || lim.wrapping_neg() < l18c {
        exc = 0;
    } else {
        exc = abs_c(l18c.wrapping_add(lim));
        l18c = lim.wrapping_neg();
    }
    let l194;
    if lim < lateral {
        exc = exc.wrapping_add(abs_c(lateral.wrapping_sub(lim)));
        l194 = lim;
    } else if lateral < lim.wrapping_neg() {
        exc = exc.wrapping_add(abs_c(lateral.wrapping_add(lim)));
        l194 = lim.wrapping_neg();
    } else {
        l194 = lateral;
    }
    // l.1164–1184.
    let d_long = abs_c(l18c.wrapping_sub(longitudinal));
    let sum = abs_c(l194.wrapping_sub(lateral)).wrapping_add(d_long);
    let mut inc = 0;
    if 0x6c < v {
        if l70.wrapping_mul(2) < d_long {
            inc = 0x1000;
        } else if l70 < d_long {
            inc = div_c(d_long.wrapping_sub(l70).wrapping_mul(0x1000), l70);
        }
    }
    AxisOutput {
        longitudinal: l18c,
        lateral: l194,
        excess: exc,
        slip: floor_0625(sum),
        inc_259c: inc,
        ran: true,
    }
}

/// What the tyres by axle leave.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TireOutput {
    pub behind: AxisOutput,
    pub front: AxisOutput,
    /// `0xab3 < 2·|1a0| + 2·|188|`: the skid that makes smoke.
    pub skid: bool,
}

/// The tyres of both axles, with the forces of [`suspension_and_transmission`].
pub fn tires_per_axis(
    c: &mut CarAi,
    l: &mut Local,
    e: &InputAi,
    materials: &[Material],
) -> TireOutput {
    let mat = |i: i32| -> Material {
        usize::try_from(i)
            .ok()
            .and_then(|i| materials.get(i))
            .copied()
            .unwrap_or_default()
    };
    let v = abs_c(l.local_1c);
    let [m17c, m184, m198, m1a8] = e.materials.map(mat);
    let behind = AxisAi {
        grip: c.c_272c,
        base_70: c.c_2730,
        base_74: c.c_2164,
        base_78: c.c_217c,
        a6c: m1a8.a6c.wrapping_add(m198.a6c),
        a84: m1a8.a84.wrapping_add(m198.a84),
        slice: l.sum_46,
    };
    let front = AxisAi {
        grip: c.c_26ec,
        base_70: c.c_26f0,
        base_74: c.c_2160,
        base_78: c.c_2178,
        a6c: m184.a6c.wrapping_add(m17c.a6c),
        a84: m17c.a84.wrapping_add(m184.a84),
        slice: l.local_1bc,
    };
    let st = axis(&behind, l.sum_46, v, l.local_64, l.local_6c);
    if st.ran {
        c.c_263c_a_2648[2] = c.c_263c_a_2648[2].wrapping_add(st.slip);
        c.c_263c_a_2648[3] = c.c_263c_a_2648[3].wrapping_add(st.slip);
        c.c_259c = c.c_259c.wrapping_add(st.inc_259c);
    }
    l.local_64 = st.longitudinal;
    l.local_6c = st.lateral;
    let sf = axis(&front, l.sum_46, v, l.local_5c, l.local_68);
    if sf.ran {
        c.c_263c_a_2648[0] = c.c_263c_a_2648[0].wrapping_add(sf.slip);
        c.c_263c_a_2648[1] = c.c_263c_a_2648[1].wrapping_add(sf.slip);
        c.c_259c = c.c_259c.wrapping_add(sf.inc_259c);
    }
    l.local_5c = sf.longitudinal;
    l.local_68 = sf.lateral;
    // The front axle's 263c/2640 are overwritten by 2644/2648, as in the original.
    c.c_25a0 = 0;
    let k = c.c_2114.wrapping_sub(1000);
    let a = c.c_263c_a_2648[2];
    let b = c.c_263c_a_2648[3];
    let a = a.wrapping_add(k.wrapping_mul(a) >> 7);
    let b = b.wrapping_add(k.wrapping_mul(b) >> 7);
    c.c_263c_a_2648 = [a.max(0), b.max(0), a.max(0), b.max(0)];
    c.c_2574_a_2580 = [sf.excess, sf.excess, st.excess, st.excess];
    let skid = 0xab3
        < abs_c(sf.excess)
            .wrapping_mul(2)
            .wrapping_add(abs_c(st.excess).wrapping_mul(2));
    TireOutput {
        behind: st,
        front: sf,
        skid,
    }
}

/// The rpm drop rule of a gear change.
pub fn pass_rpm(c: &CarAi, local_174: i32, local_1c8: i32) -> (i32, Option<i32>) {
    let i44 = c.c_2528;
    let mut v = local_1c8.wrapping_add(i44);
    if local_174 > local_1c8.wrapping_add(i44) {
        return (v, None);
    }
    let second = if i44.wrapping_sub(local_1c8) <= local_174 {
        true
    } else {
        v = i44.wrapping_sub(local_1c8);
        c.c_25d0 < 0
    };
    if !second {
        return (v, None);
    }
    let m = c.c_2520;
    v = local_174;
    if 1 < m {
        let i21 = c.c_20e8.wrapping_mul(0x1000);
        let r = i21.wrapping_sub(div_c(i21, c.rel_211c(m)).wrapping_mul(c.rel_2120(m)));
        let i44b = i44.wrapping_sub(magic_div(r, MAGIC_C650, 0x20) >> 12);
        if local_174 < i44b {
            v = i44b;
            if -1 < c.c_25d0 {
                v = local_174;
            }
        }
    }
    (v, Some(m))
}

/// The wheel forces are added to the local velocity; the torques (`VecCross` with the arms of
/// wheels `C` and `A`) give the local angular velocity.
pub fn forces_and_binary(c: &mut CarAi, l: &mut Local, wheels: &[WheelAi; 4]) {
    let [rc, _, ra, _] = *wheels;
    let i33 = rc.r24.wrapping_sub(rc.r134);
    let i35 = ra.r24.wrapping_sub(ra.r134);
    let (i28, i22) = (rc.r28, ra.r28);
    l.local_24 = l.local_24.wrapping_add(l.local_5c).wrapping_add(l.local_64);
    l.local_1cc = l.local_68.wrapping_add(l.local_6c).wrapping_add(l.local_1c);
    let a = crate::car_torque_forces::vec_cross(
        l.local_5c,
        0,
        l.local_68,
        0,
        i33.wrapping_neg(),
        i28.wrapping_neg(),
    );
    let b = crate::car_torque_forces::vec_cross(
        l.local_64,
        0,
        l.local_6c,
        0,
        i35.wrapping_neg(),
        i22.wrapping_neg(),
    );
    l.local_f0 = a[0].wrapping_add(b[0]);
    l.local_e8 = a[2].wrapping_add(b[2]);
    let g = a[1].wrapping_add(b[1]).wrapping_mul(0x40);
    l.local_54 = l.local_54.wrapping_add(div_c(g, c.c_08));
    c.c_2560 = c.c_25b4;
    if c.c_25d0 < 1 {
        let m = c.c_2520;
        if c.c_25d0 < 0 && 1 < m {
            let i23 = c.c_20e8;
            let r = i23.wrapping_sub(div_c(i23, c.rel_211c(m)).wrapping_mul(c.rel_2120(m)));
            l.local_174 = l
                .local_174
                .wrapping_sub(magic_div(r, MAGIC_C650, 0x20) >> 12);
            if l.local_174 < 0x2ee {
                l.local_174 = 0x2ee;
            }
        }
    } else {
        l.local_174 = (div_c(l.local_1c.wrapping_shl(12), c.c_20d0).wrapping_mul(0x708) >> 0x12)
            .wrapping_mul(c.rel_2120(c.c_2520))
            >> 12;
    }
}

/// What the AI step writes besides [`CarAi`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepOutputAi {
    pub local: Local,
    /// `None` in the branch without load (the tyres are skipped).
    pub tires: Option<TireOutput>,
    /// What is copied to the body `*(car+0x554)`: the matrix (`+0xc..0x1c`) and the position
    /// `car+0x18/1c/20 >> 6` (`+0x20/24/28`).
    pub matrix_body: [i16; 9],
    pub pos_body: [i32; 3],
    /// `true` ⇒ the `RandBelow(0xc)` of the limiter was consumed.
    pub drawn: bool,
    /// The effects (smoke, spray, dust), in the original's order; empty without
    /// [`ExtraAi::effects`] or without load.
    pub events: Vec<crate::car_body_effects::Event>,
}

/// What the effects read from outside [`CarAi`].
pub struct EffectsAi<'a> {
    /// `car+0x1e9c` / `car+0x1e9d` != 0.
    pub f1e9c: bool,
    pub f1e9d: bool,
    /// `car+0x206c/70/74` (the smoke point).
    pub base_smoke: [i32; 3],
    /// `DAT_006eade4`, `DAT_006fd860`.
    pub mode_eade4: i32,
    pub counter_fd860: i32,
    /// `car+0x21c4 != 0` (off the track, `0x47a70c`).
    pub car_21c4: bool,
    /// `DAT_00706268 != 0` (the rain).
    pub rain_706268: bool,
    /// `RandModulo(n)` (`0x452e20`, state `DAT_006f239c`).
    pub rand_module: &'a dyn Fn(i32) -> i32,
    /// Who spawns each particle right after its point (the `Spawn*` inside the body, from the same
    /// `RandModulo`); `None` only returns the events.
    pub spawn: Option<crate::car_body_effects::Spawn<'a>>,
}

/// The tables and functions the step reads from outside.
pub struct ExtraAi<'a> {
    /// `DAT_004bcf6c..` per material.
    pub materials: &'a [Material],
    /// `car+0x22a8` e `car+0x23c8`.
    pub tab_pitching: &'a crate::car_wheel_distribution::Table,
    pub tab_sway: &'a crate::car_wheel_distribution::Table,
    /// `DAT_004b619a[i & 0xfff]`.
    pub sen: &'a dyn Fn(usize) -> i32,
    /// What `RandBelow(0xc)` would return (only consumed with the limiter).
    pub rand_below_12: i32,
    /// The inputs of the effects. `None` does not run them (and does not consume `RandModulo`).
    pub effects: Option<EffectsAi<'a>>,
}

/// `CarUpdateBodyAi` without the contacts (they come in `e`). The effects are only requests for
/// particles.
pub fn body_step_ai(
    c: &mut CarAi,
    e: &InputAi,
    car_538: u8,
    x: &ExtraAi,
) -> Option<StepOutputAi> {
    zero_in_start(c);
    let m_b20 = c.matrix;
    let mut l = suspension_and_transmission(c, e, car_538, x.materials)?;
    let mut tires = None;
    let mut events = Vec::new();
    if !l.without_load {
        let p = tires_per_axis(c, &mut l, e, x.materials);
        tires = Some(p);
        // With the matrix (`car+0xa4`) and the position (`car+0x18/1c/20`) at this point.
        if let Some(fx) = &x.effects {
            let wheel = |r: WheelAi| [r.r20, r.r24, r.r28];
            events = crate::car_body_effects::body_ai_effects_with(
                &crate::car_body_effects::EffectInput {
                    f1e9c: fx.f1e9c,
                    f1e9d: fx.f1e9d,
                    base_smoke: fx.base_smoke,
                    matrix: c.matrix,
                    pos_18_1c_20: [c.c_18, c.c_1c, c.c_20],
                    mode_eade4: fx.mode_eade4,
                    vel_262c: c.c_262c,
                    counter_fd860: fx.counter_fd860,
                    car_21c4_zero: !fx.car_21c4,
                    dat_6c1ab0: 0,
                    local_16c: e.materials[2], // `local_198` (l.1472)
                    local_174: e.materials[3], // `local_1a8` (l.1497)
                    wheel_2770: wheel(e.wheels[2]),
                    wheel_2774: wheel(e.wheels[3]),
                    smoke: p.skid, // `bVar49` (l.1319)
                },
                fx.rain_706268,
                |n| (fx.rand_module)(n),
                fx.spawn,
            );
        }
        forces_and_binary(c, &mut l, &e.wheels);
    }
    // The ceilings.
    let l1c0 = c.c_2564.clamp(-0x8000, 0x7fff);
    let l1b8 = c.c_256c.clamp(-0x8000, 0x7fff);
    let f0 = (l.local_f0 >> 5)
        .wrapping_add(
            (c.c_08.wrapping_mul(c.c_518) >> 0x12)
                .wrapping_add(c.c_7c)
                .wrapping_mul(0x40),
        )
        .clamp(-0x4000, 0x4000);
    l.local_f0 = f0;
    // Pitch and roll (the player's `distribute`, with a ceiling of 500 for the roll).
    use crate::car_wheel_distribution::{distribute, Input, State};
    let [rc, _, ra, _] = e.wheels;
    let ed = Input {
        flags_2108: c.c_2108,
        local_134: l.local_15c,
        ivar15: l.ivar13,
        ivar20: l.ivar19,
        ivar32: c.c_20fc,
        ivar34: c.c_2100,
        ivar31: rc.r28,
        ivar25: ra.r28,
        ivar33: rc.r20,
        ivar14: ra.r20,
        car_2568: c.c_2568,
        car_0c: c.c_08,
        car_520: c.c_520,
        local_e8: l.local_f0,
        local_e0: l.local_e8,
        local_20c: l1c0,
        local_194: l1b8,
        tab_pitching: x.tab_pitching,
        tab_sway: x.tab_sway,
        mat_b20: m_b20,
        sen: x.sen,
        sway_ceiling: Some(500),
    };
    let mut est = State {
        local_fc: l.heights[0],
        local_10c: l.heights[1],
        local_114: l.heights[2],
        local_124: l.heights[3],
        local_60: l.local_58,
        local_58: l.local_50,
        local_17c: l.local_1ac,
        local_180: l.local_1b0,
        matrix: c.matrix,
    };
    distribute(&ed, &mut est);
    l.heights = [est.local_fc, est.local_10c, est.local_114, est.local_124];
    l.local_58 = est.local_60;
    l.local_50 = est.local_58;
    c.matrix = est.matrix;
    // The damping and the closing.
    let v = crate::car_step_closing::stopped_damping(
        c.c_4ac,
        c.c_2600,
        [l.local_58, l.local_54, l.local_50],
        [l.local_24, l.local_20],
        l.local_1cc,
    );
    [l.local_58, l.local_54, l.local_50] = v.rot;
    [l.local_24, l.local_20, l.local_1c] = v.vel;
    c.c_8c_90_94 = rotate_to_world(&m_b20, v.rot);
    c.c_30_34_38 = rotate_to_world(&m_b20, v.vel);
    // The heights (those of the player) and the copy to the body.
    let alt =
        crate::car_torque_forces::slot_heights(&crate::car_torque_forces::HeightInput {
            local_fc: l.heights[0],
            local_10c: l.heights[1],
            local_114: l.heights[2],
            local_124: l.heights[3],
            axis: [c.matrix[1] as i32, c.matrix[4] as i32, c.matrix[7] as i32],
            car_pos: [c.c_18, c.c_1c, c.c_20],
        });
    [c.c_18, c.c_1c, c.c_20] = alt.car_pos;
    c.c_25e8_25ec_25f0_25f4 = alt.car_25e8;
    let matrix_body = c.matrix;
    let pos_body = [c.c_18 >> 6, c.c_1c >> 6, c.c_20 >> 6];
    // l.2007–2064: o rpm.
    c.c_2598 = l.local_178;
    if c.c_25e5 == 0 {
        if c.c_2524 < 0x2ee {
            l.local_174 = 0x2ee;
        } else {
            let cut = c.c_209c;
            if cut <= c.c_2524 {
                if cut < l.local_174 {
                    c.c_20a0 = 1;
                    l.local_174 = cut;
                } else if l.local_174 < 0x2ee {
                    l.local_174 = 0x2ee;
                }
            }
        }
    } else {
        l.local_174 = 0x2ee;
    }
    let old = c.c_2528;
    let (rpm, _) = pass_rpm(c, l.local_174, l.local_1c8);
    c.c_2524 = rpm;
    if c.c_209c.wrapping_sub(0x14) < rpm || c.c_20a0 == 0 {
        if rpm < c.c_209c {
            if rpm < 0x2ee {
                c.c_2524 = 0x2ee;
            }
        } else {
            c.c_20a0 = 1;
        }
    } else {
        c.c_20a0 = 0;
    }
    let mut drawn = false;
    if c.c_20a0 != 0 && old.wrapping_sub(0x14) < c.c_2524 {
        drawn = true;
        c.c_2524 = old
            .wrapping_sub(0x28)
            .wrapping_add(x.rand_below_12.wrapping_mul(-0x14));
    }
    c.c_252c = c.c_2528;
    c.c_2528 = rpm;
    c.c_2108 = l.local_15c;
    Some(StepOutputAi {
        local: l,
        tires,
        matrix_body,
        pos_body,
        drawn,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    fn car() -> CarAi {
        CarAi {
            matrix: ID,
            c_08: 0x400,
            c_78: 0x100,
            c_20fc: 2,
            c_2100: 2,
            c_20d0: 0x800,
            c_20e4: 6000,
            c_20dc: 0x2000,
            c_24f8: 0x1000,
            c_2194: 0x7fff,
            c_2108: 0xf,
            c_2154: 1,
            c_211c: [0, 3000, 2000, 1500, 1200, 1000, 900, 800],
            ..Default::default()
        }
    }

    fn input(heights: [i32; 4]) -> InputAi {
        InputAi {
            heights,
            materials: [0; 4],
            gravity_y: -0x83,
            dat_6c1a74: 90,
            ..Default::default()
        }
    }

    const MATS: [Material; 1] = [Material {
        a6c: 0x1000,
        a70: 7,
        a84: 0x900,
    }];

    #[test]
    fn with_538_nothing_runs() {
        let mut c = car();
        assert_eq!(
            suspension_and_transmission(&mut c, &input([0; 4]), 1, &MATS),
            None
        );
        assert_eq!(c, car());
    }

    #[test]
    fn without_wheels_car_falls() {
        let mut c = car();
        let l = suspension_and_transmission(&mut c, &input([0x300; 4]), 0, &MATS).unwrap();
        assert_eq!(c.c_2600, 0);
        assert_eq!(c.c_1c, -0x83 - 0x100);
        assert_eq!(c.c_2570, 0);
        assert!(l.without_load);
        assert_eq!(l.local_178, l.engine_force);
        assert_eq!(c.c_530, 0);
    }

    #[test]
    fn four_wheels_add_table_seat() {
        let mut c = car();
        c.table_21d0[2 * 3 + 2].f_21dc = 100;
        c.table_21d0[2 * 3 + 2].f_21e4 = 30;
        c.c_25e8_25ec_25f0_25f4 = [40, 40, 40, 40];
        c.c_20c0 = 0x20;
        let l = suspension_and_transmission(&mut c, &input([10, 20, 30, 40]), 0, &MATS).unwrap();
        assert_eq!(c.c_2600, 4);
        assert_eq!(c.c_530, 4 * 7);
        assert_eq!(c.c_26cc, 0x1000);
        assert_eq!(c.c_26d0, 0x900);
        assert_eq!(l.heights, [85, 95, 105, 115]);
        assert_eq!(c.c_2564, 100 - 40);
        assert_eq!(c.c_256c, 100 - 30);
        assert_eq!(c.c_2568, 0x100 + 0x83);
        assert_eq!(c.c_18, 0);
        assert_eq!(c.c_2624_a_2627, [0; 4]);
    }

    #[test]
    fn three_wheels_divide_per_three() {
        let mut c = car();
        let l = suspension_and_transmission(&mut c, &input([0, 0, 0, 0x300]), 0, &MATS).unwrap();
        assert_eq!(c.c_2600, 3);
        assert_eq!(c.c_26cc, 0x3000 / 3);
        assert_eq!(c.c_26d0, 0x1b00 / 3);
        assert_eq!(l.local_150 + l.local_16c, 3);
        assert_eq!(c.c_1c, 0);
    }

    #[test]
    fn curve_in_plateau_is_box_to_first() {
        let after_sign = InputAi {
            dat_6c1a74: -1,
            ..input([0x300; 4])
        };
        let mut c = car();
        c.c_2524 = 6100;
        c.c_2520 = 3;
        c.c_209c = 7000;
        let l = suspension_and_transmission(&mut c, &after_sign, 0, &MATS).unwrap();
        assert_eq!(l.engine_force, 0x2000);
        assert_eq!(c.c_2520, 3);
        let mut c = car();
        c.c_2524 = 700;
        c.c_2520 = 3;
        c.c_209c = 7000;
        let _ = suspension_and_transmission(&mut c, &after_sign, 0, &MATS).unwrap();
        assert_eq!(c.c_2520, 1);
        assert_eq!(c.c_25d0, 6);
        let _ = suspension_and_transmission(&mut c, &after_sign, 0, &MATS).unwrap();
        assert_eq!(c.c_25d0, 5);
        let mut c = car();
        c.c_2524 = 700;
        c.c_2520 = 3;
        let _ = suspension_and_transmission(&mut c, &input([0x300; 4]), 0, &MATS).unwrap();
        assert_eq!((c.c_2520, c.c_25d0), (3, 0));
    }

    #[test]
    fn before_sign_runs_branch_without_transmission() {
        let mut c = car();
        c.c_2570 = 0;
        c.c_25a4 = 5;
        c.c_4ac = 9;
        c.table_21d0[2 * 3 + 2].f_21e0 = 0x400; // `car+0x2570 = 0x400 + iVar22 > 0`
        let mut e = input([0, 0, 0, 0]);
        e.vel_local = [0x100, 0, 0];
        e.wheels = [
            WheelAi {
                r28: 0x400,
                ..Default::default()
            },
            WheelAi {
                r28: 0x400,
                ..Default::default()
            },
            WheelAi {
                r28: -0x300,
                ..Default::default()
            },
            WheelAi {
                r28: -0x300,
                ..Default::default()
            },
        ];
        let l = suspension_and_transmission(&mut c, &e, 0, &MATS).unwrap();
        assert!(!l.without_load);
        assert_eq!((c.c_25a4, c.c_25a8, c.c_4ac), (0, 0, 0));
        assert_eq!(c.c_511, 1);
        assert_eq!(l.between_axes, 0x700);
        assert_eq!(l.lateral_force, 0);
        assert_eq!(l.local_64 + l.local_5c, -0x100);
        assert_eq!(l.local_178, 0);
    }
}

#[cfg(test)]
mod tire_tests {
    use super::*;

    fn base_axis() -> AxisAi {
        AxisAi {
            grip: 0x1000,
            base_70: 0x100,
            base_74: 0x80,
            base_78: 0x40,
            a6c: 0x1000,
            a84: 0x4000,
            slice: 0x800,
        }
    }

    #[test]
    fn floor_0625_check() {
        assert_eq!(floor_0625(3), 1);
        assert_eq!(floor_0625(-3), -2);
        assert_eq!(floor_0625(8), 5);
    }

    #[test]
    fn without_slice_axis_does_not_run() {
        let mut x = base_axis();
        x.slice = 0;
        let s = axis(&x, 0x800, 10, 500, 500);
        assert_eq!(
            (s.longitudinal, s.lateral, s.excess, s.ran),
            (0, 0, 1, false)
        );
        let mut x = base_axis();
        x.a6c = 0;
        assert!(!axis(&x, 0x800, 10, 500, 500).ran);
    }

    #[test]
    fn friction_stopped_box_cuts_in_limit() {
        let x = base_axis();
        let s = axis(&x, 0x800, 0, 0x900, -0xa00);
        assert_eq!(s.longitudinal, 0x800);
        assert_eq!(s.lateral, -0x800);
        assert_eq!(s.excess, 0x100 + 0x200);
        assert_eq!(s.slip, floor_0625(0x100 + 0x200));
        assert_eq!(s.inc_259c, 0);
        let s = axis(&x, 0x800, 0, 0x100, 0x100);
        assert_eq!(
            (s.longitudinal, s.lateral, s.excess, s.slip),
            (0x100, 0x100, 0, 0)
        );
    }

    #[test]
    fn move_longitudinal_divides_by_stiffness() {
        let x = base_axis();
        let s = axis(&x, 0x800, 0x400, 0x200, 0x400);
        assert_eq!(s.longitudinal, div_c(0x200 << 12, 0x10c0));
        assert_eq!(s.lateral, 0x400);
        assert_eq!(s.excess, 0);
        let d = abs_c(s.longitudinal - 0x200);
        assert_eq!(s.slip, floor_0625(d));
        assert_eq!(s.inc_259c, 0);
    }

    #[test]
    fn front_divides_by_slice_rear() {
        let x = base_axis();
        let a = axis(&x, 0x800, 0x400, 0x200, 0x400);
        let b = axis(&x, 0x400, 0x400, 0x200, 0x400);
        assert_ne!(a.longitudinal, b.longitudinal);
    }

    #[test]
    fn accumulators_stay_with_from_rear() {
        let mut c = CarAi {
            c_272c: 0x1000,
            c_26ec: 0x1000,
            c_2114: 1000 + 128,
            ..Default::default()
        };
        let mats = [Material {
            a6c: 0x800,
            a70: 0,
            a84: 0,
        }];
        let mut l = Local {
            sum_46: 0x800,
            local_1bc: 0x800,
            local_64: 0xa00,
            local_6c: 0,
            local_5c: 0x100,
            local_68: 0,
            ..Default::default()
        };
        let e = InputAi::default();
        let p = tires_per_axis(&mut c, &mut l, &e, &mats);
        assert_eq!(p.behind.longitudinal, 0x800);
        assert_eq!(p.behind.excess, 0x200);
        assert_eq!(p.front.excess, 0);
        let esc = floor_0625(0x200);
        assert_eq!(c.c_263c_a_2648, [esc * 2, esc * 2, esc * 2, esc * 2]);
        assert_eq!(c.c_2574_a_2580, [0, 0, 0x200, 0x200]);
        assert!(!p.skid);
        assert_eq!(l.local_64, 0x800);
    }
}

#[cfg(test)]
mod step_tests {
    use super::*;
    use crate::car_wheel_distribution::Table;

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    fn sine(i: usize) -> i32 {
        ((i as f64) * std::f64::consts::TAU / 4096.0)
            .sin()
            .mul_add(4096.0, 0.0)
            .round() as i32
    }

    fn car() -> CarAi {
        CarAi {
            matrix: ID,
            c_08: 0x400,
            c_78: 0x100,
            c_20fc: 2,
            c_2100: 2,
            c_20d0: 0x800,
            c_20e4: 6000,
            c_20e0: 8000,
            c_209c: 7000,
            c_2194: 0x7fff,
            c_2108: 0xf,
            c_2154: 1,
            c_2524: 0x2ee,
            c_2528: 0x2ee,
            c_211c: [0, 3000, 2000, 1500, 1200, 1000, 900, 800],
            c_263c_a_2648: [5, 6, 7, 8],
            c_530: 99,
            ..Default::default()
        }
    }

    #[test]
    fn step_runs_and_zeros_in_start() {
        let mut c = car();
        let tab = Table::default();
        let x = ExtraAi {
            materials: &[],
            tab_pitching: &tab,
            tab_sway: &tab,
            sen: &sine,
            rand_below_12: 0,
            effects: None,
        };
        let e = InputAi {
            heights: [0x300; 4],
            gravity_y: -0x83,
            dat_6c1a74: 90,
            ..Default::default()
        };
        let s = body_step_ai(&mut c, &e, 0, &x).unwrap();
        assert_eq!(c.c_530, 0);
        assert_eq!(c.c_263c_a_2648, [0; 4]);
        assert_eq!(s.matrix_body, c.matrix);
        assert_eq!(s.pos_body, [c.c_18 >> 6, c.c_1c >> 6, c.c_20 >> 6]);
        assert!(s.tires.is_none(), "no wheels on the ground: no load");
        let mut c = car();
        assert!(body_step_ai(&mut c, &e, 1, &x).is_none());
        assert_eq!(c.c_530, 0);
    }

    #[test]
    fn with_uneven_wheels_matrix_wheel() {
        let mut c = car();
        let mut tab = Table::default();
        tab[2][2].o04 = 0x1000;
        let x = ExtraAi {
            materials: &[Material {
                a6c: 0x1000,
                a70: 0,
                a84: 0,
            }],
            tab_pitching: &tab,
            tab_sway: &Table::default(),
            sen: &sine,
            rand_below_12: 0,
            effects: None,
        };
        c.c_25e8_25ec_25f0_25f4 = [0, 0, 0x200, 0x200];
        let e = InputAi {
            heights: [0, 0, 0, 0],
            gravity_y: -0x83,
            dat_6c1a74: 90,
            wheels: [
                WheelAi {
                    r28: 0x400,
                    r20: -0x100,
                    ..Default::default()
                },
                WheelAi {
                    r28: 0x400,
                    r20: 0x100,
                    ..Default::default()
                },
                WheelAi {
                    r28: -0x300,
                    r20: -0x100,
                    ..Default::default()
                },
                WheelAi {
                    r28: -0x300,
                    r20: 0x100,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        c.table_21d0[2 * 3 + 2].f_21e0 = 0x400;
        let before = c.matrix;
        let s = body_step_ai(&mut c, &e, 0, &x).unwrap();
        assert!(s.tires.is_some());
        assert_ne!(c.matrix, before, "the matrix did not rotate");
        assert_eq!([c.matrix[0], c.matrix[3], c.matrix[6]], [0x1000, 0, 0]);
    }
}
