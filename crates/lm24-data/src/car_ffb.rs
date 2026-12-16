//! The force feedback maths of `FUN_00483a40` (`0x483a40`) as a pure function, called once per race
//! step with a wheel connected.
//!
//! Calls of the original: `g_dwFfRoadGrip(grip)` = `[0x708878]`, `g_dwFfRoughGround(rough, grip)` =
//! `[0x70887c]`, `g_dwFfAutoCentreGain(c)` = `[0x708870]`.

pub const C_4948: f32 = f32::from_bits(0x3a83_126f);
pub const C_494C: f32 = f32::from_bits(0x3c23_d70a);
pub const C_4950: f32 = f32::from_bits(0x42a3_e38e);
pub const C_4954: f32 = f32::from_bits(0x4639_0000);

/// The fields used of the 0x60 row of the material table (`0x4bcf00 + mat*0x60`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FfbMaterials {
    /// `+0x6c` (only added for wheels 0 and 1).
    pub i_6c: i32,
    /// `+0x70` (only added for wheels 0 and 1).
    pub i_70: i32,
    /// `+0x8c` (float; maximum between wheels).
    pub f_8c: f32,
    /// `+0x90` (i16).
    pub s_90: i16,
    /// `+0x92` (i16).
    pub s_92: i16,
}

/// Wheels in the original's order: `[0]=+0x2780`, `[1]=+0x2778`, `[2]=+0x2790`, `[3]=+0x2788`
/// (`None` = null pointer).
#[derive(Debug, Clone, PartialEq)]
pub struct FfbInput {
    pub c262c: i32,
    pub c4ac: i32,
    /// `DAT_006c1a74`.
    pub count_6c1a74: i32,
    /// `DAT_00706264` (enters as `*5>>2` in the grip).
    pub g_706264: i32,
    pub wheels: [Option<FfbMaterials>; 4],
    pub c2574: i32,
    pub c257c: i32,
    pub c2580: i32,
    pub c25d0: i32,
    pub f1ed4_1ed7: [bool; 4],
    /// `car+0x2624..0x2627` (only `[0]` and `[1]` are read; `==2` => random ratio).
    pub c2624_2627: [i8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FfbOutput {
    pub grip: i32,
    /// `Some(rough)` if `g_dwFfRoughGround` is called.
    pub rough: Option<i32>,
    /// 2nd argument of `RoughGround` (0 when `rough` is `None`).
    pub rough_grip: i32,
    pub centering: i32,
}

fn floor_i(x: f64) -> i32 {
    x.floor() as i32
}

/// Version with an injected RNG (`rand(n)` = `FUN_00452e20`), called for wheels 0/1 when
/// `c2624_2627[0|1] == 2`.
pub fn compute_ffb_with(e: &FfbInput, rand: &mut dyn FnMut(i32) -> i32) -> FfbOutput {
    let f = ((e.c262c.wrapping_abs().wrapping_mul(30)) as f64 / C_4954 as f64) as f32;
    if !(e.count_6c1a74 < 0 && e.c4ac.wrapping_abs() > 0xff) {
        return FfbOutput {
            grip: 35000,
            rough: Some(0),
            rough_grip: 0,
            centering: 0,
        };
    }
    let (mut l1c, mut ratio, mut l28) = (0f32, 0f32, 0f32);
    let (mut s6c, mut s70, mut ebp, mut ebx) = (0i32, 0i32, 0i32, 0i32);
    let mut n: i8 = 0;
    let rt = |m: &FfbMaterials| (m.s_92.wrapping_sub(m.s_90) as f64 / C_4950 as f64) as f32;
    for (i, r) in e.wheels.iter().enumerate() {
        let Some(m) = r else { continue };
        if n == 0 && i == 0 {
            l1c = m.f_8c;
        } else if (l1c.to_bits() & 0x7fff_ffff) == 0 || l1c < m.f_8c {
            l1c = m.f_8c;
        }
        let mut v = rt(m);
        if i < 2 {
            s6c = s6c.wrapping_add(m.i_6c);
            s70 = s70.wrapping_add(m.i_70);
            ebp = ebp.wrapping_add(e.c2574);
            if e.c2624_2627[i] == 2 {
                v = rand(floor_i(v as f64)) as f32;
            }
        }
        if i == 2 {
            ebx = e.c257c;
        }
        if i == 3 {
            ebx = ebx.wrapping_add(e.c2580);
        }
        ratio = (v as f64 + ratio as f64) as f32;
        l28 = (l28 as f64 + m.s_90 as f64) as f32;
        n += 1;
    }
    // grip
    let edx = e.g_706264.wrapping_mul(5) >> 2;
    let ebp = ebp.min(5000).wrapping_mul(8);
    let mut g = s70
        .wrapping_add(s6c)
        .wrapping_mul(4)
        .wrapping_sub(e.c4ac >> 1)
        .wrapping_sub(edx)
        .wrapping_sub(ebp);
    g = g.clamp(0, 0x9c40);
    let f1 = e.f1ed4_1ed7;
    if f1[0] || f1[1] {
        g = (g + 0x4e20).min(0x9c40);
    }
    if n != 0 {
        ratio = (ratio as f64 / n as f64) as f32;
        l28 = (l28 as f64 / n as f64) as f32;
    }
    let mut esi = floor_i(ratio as f64 * f as f64 + l28 as f64);
    let mut eax = if (l1c.to_bits() & 0x7fff_ffff) == 0 {
        0
    } else {
        let d = (f as f64 + C_494C as f64) * C_4948 as f64;
        floor_i(l1c as f64 / d)
    };
    if ebx.wrapping_add(ebp) > 0x400 {
        esi = esi.wrapping_add(ebx.wrapping_mul(3)).wrapping_add(ebp);
        if eax == 0 {
            eax = 2000;
        }
    }
    let a = e.c25d0.wrapping_abs();
    if a == 1 || a == 2 {
        eax = 1000;
        esi = 0x9c4;
    }
    if f1.iter().any(|&b| b) {
        eax = 500;
        esi = 9999;
    }
    esi = esi.min(9999);
    eax = eax.clamp(0, 100000);
    let centering = if f1[0] || f1[1] {
        0
    } else {
        ((e.c262c.wrapping_abs() >> 5) + 0x222e).min(10000)
    };
    FfbOutput {
        grip: g,
        rough: if eax != 0 { Some(esi) } else { None },
        rough_grip: if eax != 0 { eax } else { 0 },
        centering,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_constants() {
        assert!((C_4948 - 0.001).abs() < 1e-7);
        assert!((C_494C - 0.01).abs() < 1e-7);
        assert_eq!(C_4954, 11840.0);
    }
}
