//! `FUN_004551e0`: the game recentres the car body with the `CG1 a b` of `lmcars.ls` and moves the
//! 4 wheels; `car+0x20ec/20f0` come from there.
//!
//! The game's `/100` rounds down, also for negatives.

const K: i64 = 0x51EB_851F;

/// `x / 100` as the game does it (rounds down, also for negatives).
pub fn game_div100(x: i32) -> i32 {
    let x = i64::from(x);
    let s = x >> 63;
    let r = (((x ^ s) * K) >> 37) ^ s;
    r as i32
}

/// The displacements `FUN_004551e0` subtracts: `(sy, sz)`. `ymin` is `mesh+0xcc` (i16);
/// `z_front`/`z_behind` come from the wheels.
pub fn displacements(ymin: i32, z_front: i32, z_behind: i32, cg1: (i32, i32)) -> (i32, i32) {
    let (a, b) = cg1;
    let sy = ymin + game_div100(a * 0x8f);
    let sz = z_behind + game_div100((z_front - z_behind) * b);
    (sy, sz)
}

/// Position of the wheel after the recentring: `(y, z)` = `(y − sy, z − sz)`.
pub fn recentered_wheel(y: i32, z: i32, (sy, sz): (i32, i32)) -> (i32, i32) {
    (y - sy, z - sz)
}

/// `car+0x20ec = car+0x20f0`: the `y` of the recentred wheel.
pub fn car_20ec_20f0(y_payload: i32, sy: i32) -> i32 {
    y_payload - sy
}

/// The car geometry constants the new body reads. The wheel indices are the slots: 0 = FL, 1 = FR,
/// 2 = BL, 3 = BR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarGeometry {
    pub car_20ec: i32,
    pub car_20f0: i32,
    pub car_20f4: i32,
    pub car_20f8: i32,
    pub car_20fc: i32,
    pub car_2100: i32,
    pub wheel_134: [i16; 4],
    /// Recentred `wheel+0x28` of wheels `2768` (FL) and `2770` (BL).
    pub z_front: i32,
    pub z_behind: i32,
}

/// Produces `car+0x20ec/20f0/20f4/20f8/20fc/2100` and `wheel+0x134`. `wheels`: `[y, z]` of the
/// payload (before the recentring) per slot.
pub fn car_geometry(
    wheels: [[i32; 2]; 4],
    wheel_134: [i16; 4],
    ymin: i32,
    cg1: (i32, i32),
    field03: i32,
    field04: i32,
    field05: i32,
) -> CarGeometry {
    let (sy, sz) = displacements(ymin, wheels[0][1], wheels[2][1], cg1);
    let c5 = field05.clamp(field04 - 0x8000, field04 + 0x8000);
    CarGeometry {
        car_20ec: car_20ec_20f0(wheels[0][0], sy),
        car_20f0: car_20ec_20f0(wheels[2][0], sy),
        car_20f4: (-field03) >> 12,
        car_20f8: (-field03) >> 12,
        car_20fc: field04 >> 12,
        car_2100: c5 >> 12,
        wheel_134,
        z_front: wheels[0][1] - sz,
        z_behind: wheels[2][1] - sz,
    }
}

/// `+0x20/+0x24/+0x28` of the 4 wheel blocks (`car+0x2768/276c/2770/2774`, slots FL, FR, BL, BR) as
/// `FUN_004551e0` leaves them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BlockPositions {
    pub x: [i32; 4],
    pub y: [i32; 4],
    pub z: [i32; 4],
}

/// Positions `x/y/z` per slot. `wheels`: `[y, z]` of the payload (before the recentring); `x`:
/// `payload +0x00`.
pub fn block_positions(
    x: [i32; 4],
    wheels: [[i32; 2]; 4],
    ymin: i32,
    cg1: (i32, i32),
) -> BlockPositions {
    let s = displacements(ymin, wheels[0][1], wheels[2][1], cg1);
    let mut p = BlockPositions {
        x,
        ..Default::default()
    };
    for i in 0..4 {
        let (y, z) = recentered_wheel(wheels[i][0], wheels[i][1], s);
        p.y[i] = y;
        p.z[i] = z;
    }
    p
}

/// `car+0x210c`/`0x2110` (`FUN_00486360`), from the recentred `wheel+0x28` of wheels
/// `*(car+0x2768)`/`*(car+0x2770)`.
pub fn car_210c_2110(z_front: i32, z_behind: i32, field01: i32, field02: i32) -> (i32, i32) {
    let d = z_front - z_behind;
    let q = |x: i32| -> i32 {
        if d == 0 {
            return 0;
        }
        (x.wrapping_div(d).wrapping_add(x.wrapping_rem(d) >> 31)) >> 1
    };
    let a = -(q(z_behind.wrapping_mul(0x83)).wrapping_mul(field01) >> 12);
    let b = q(z_front.wrapping_mul(0x83)).wrapping_mul(field02) >> 12;
    (a, b)
}

/// `(a, b)` of the last `CG1` before `CAR <model> <name>` (matches either one) in `lmcars.ls`.
pub fn car_cg1(ls: &crate::ls::LevelScript, model: &str) -> Option<(i32, i32)> {
    let mut last = None;
    for c in &ls.commands {
        match c.keyword.as_str() {
            "CG1" => last = Some((c.arg_i64(0)? as i32, c.arg_i64(1)? as i32)),
            "CAR" if (0..2).any(|i| c.arg(i).is_some_and(|m| m.eq_ignore_ascii_case(model))) => {
                return last;
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn division_per_100_rounds_per_low() {
        assert_eq!(game_div100(5720), 57);
        assert_eq!(game_div100(0), 0);
        assert_eq!(game_div100(-1), -1);
        assert_eq!(game_div100(-100), -1);
        assert_eq!(game_div100(-101), -2);
        assert_eq!(game_div100(17082), 170);
    }

    #[test]
    fn panoz_20ec_minus_15() {
        let (sy, sz) = displacements(-75, 207, -231, (40, 39));
        assert_eq!(sy, -18);
        assert_eq!(sz, -231 + 170);
        assert_eq!(car_20ec_20f0(-33, sy), -15);
        assert_eq!(recentered_wheel(-33, 207, (sy, sz)).0, -15);
    }

    #[test]
    fn panoz_producer() {
        let g = car_geometry(
            [[-33, 207], [-33, 207], [-33, -231], [-33, -231]],
            [55; 4],
            -75,
            (40, 39),
            3 << 12,
            9 << 12,
            10 << 12,
        );
        assert_eq!((g.car_20ec, g.car_20f0), (-15, -15));
        assert_eq!(
            (g.car_20f4, g.car_20f8, g.car_20fc, g.car_2100),
            (-3, -3, 9, 10)
        );
    }

    #[test]
    fn cg1_and_from_next_car() {
        let ls = crate::ls::LevelScript::parse(
            "CG1 39 38\nCAR LMCAR01 A\nCG1 40 39\nCAR LMCAR02 B\nCAR LMCAR03 C",
        );
        assert_eq!(car_cg1(&ls, "lmcar02"), Some((40, 39)));
        assert_eq!(car_cg1(&ls, "LMCAR03"), Some((40, 39)));
        assert_eq!(car_cg1(&ls, "LMCAR09"), None);
    }

    #[test]
    fn the_210c_2110_has_sign_and_panoz_scale() {
        let (a, b) = car_210c_2110(267, -170, 90_000, 92_000);
        assert!(a > 0 && b > 0);
        assert_eq!(car_210c_2110(1, 1, 5, 5), (0, 0));
    }
}
