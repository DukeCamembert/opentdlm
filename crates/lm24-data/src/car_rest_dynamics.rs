//! The rest of `CarDynamics` (`0x474700`): pure pieces.

/// `car+0x2654 = (X + 2654) >> 1` (brake light).
pub fn filter_2654(c2654: i32, c2500: i32, c262c: i32, c24f8: i32, c21b8: i32) -> i32 {
    let x = if c2500 < 1 || c262c < 0 {
        if c262c > -2 || c2500 != 0 || c24f8 < 1 {
            0
        } else {
            c21b8
        }
    } else {
        c21b8
    };
    x.wrapping_add(c2654) >> 1
}

/// The 1st writer of `+0x25e4` (`CarDynamics` `0x4745e9`), by height: sets it to 1 when the car
/// fell below `DAT_006fb758 - 0x2e4`.
pub fn recovery_25e4_height(c1c_shr6: i32, dat_6fb758: i32, c1ec8: i32) -> bool {
    c1c_shr6 < dat_6fb758.wrapping_sub(0x2e4) && c1ec8 == 0
}

/// The 2nd writer of `+0x25e4` (`CarDynamics` `0x474985..0x4749ca`), by being stuck. Only runs with
/// `+0x25e4` at 0.
pub fn recovery_25e4_stuck(c25d4: i32, c25e5: bool, c2600: i32, c4b0: i16) -> bool {
    c25d4 >= crate::car_sim::RECOVERY_TIMER && !c25e5 && !(c2600 == 0 && c4b0 == 0)
}

/// `car+0x25ac/0x25b0` (`0x474b00`): `a = ang − (inc >> 6)`; `a < 0` → `+0x1000`; `a > 0x1000` →
/// `−0x1000` (both tests, one after the other).
pub fn wheel_angle(ang: i32, inc: i32) -> i32 {
    let mut a = ang - (inc >> 6);
    if a < 0 {
        a += 0x1000;
    }
    if a > 0x1000 {
        a -= 0x1000;
    }
    a
}

/// State of the flags written in the screen 1 branch (`DAT_006ea98c == 1`) of `CarDynamics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlagsScreen1 {
    pub f1e9c: bool,
    pub f1e9d: bool,
    pub f1e9e: bool,
    pub c514: bool,
    pub c25e5: bool,
}

/// `|DAT_006c1aa0*100 …| < 600`: one's complement abs (`x ^ sign`) after `(|x| * DAT_004a4944) >>
/// 0x24` in 64 bits.
pub fn screen1_threshold(dat_6c1aa0: i32, dat_4a4944: u32) -> bool {
    let x = dat_6c1aa0.wrapping_mul(100);
    let s = (x >> 31) as u32;
    let m = ((((x as u32) ^ s) as u64).wrapping_mul(dat_4a4944 as u64) >> 0x24) as u32;
    ((m ^ s) as i32) < 600
}

/// `DAT_004a4944`: `0x88888889` ≈ 2^35/15, so `(|x|*k)>>36 = |x|/30`, and `|timer*100|/30 < 600` ⇔
/// `|timer| < 180` steps.
pub const DAT_4A4944: u32 = 0x8888_8889;

/// The threshold of `CarDynamics`: `|DAT_006c1aa0·100|·0x88888889>>36 < 600`.
pub fn threshold_real_screen1(dat_6c1aa0: i32) -> bool {
    screen1_threshold(dat_6c1aa0, DAT_4A4944)
}

/// `DAT_006fb76c` (`0x400`).
pub const DAT_6FB76C: i32 = 0x400;

/// Effects, besides the flags, of the "end" block of `CarDynamics` (`0x473e90`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GlobalEnd {
    /// The `else` branch (`21cc >= 0`): stops the game. The caller pauses the sound and the radio.
    pub to_game: bool,
    /// `DAT_006eacf8 = -1` (only in the `else` branch, always).
    pub dat_6eacf8: Option<i32>,
    /// `DAT_004bd998 = 1` (only in the `else` branch and with `6ea98c != 1`).
    pub dat_4bd998: Option<i32>,
    /// `DAT_004bd988+0x514 = 1` (`else` branch, when the player's `+0x513` is 0).
    pub abandon_player: bool,
}

/// The "end" block: `end = 1e9c != 0 || car+0x2090 == 0 || …` (a burst tyre or engine, no fuel).
pub fn end_block(
    mut f: FlagsScreen1,
    end: bool,
    c21cc_negative: bool,
    c513: bool,
    dat_6ea98c: i32,
    player_c513: bool,
) -> (FlagsScreen1, GlobalEnd) {
    let mut g = GlobalEnd::default();
    if !end {
        return (f, g);
    }
    if c21cc_negative {
        if !c513 {
            f.c514 = true;
            f.c25e5 = true;
        }
    } else {
        g.to_game = true;
        g.abandon_player = !player_c513;
        if dat_6ea98c != 1 {
            g.dat_4bd998 = Some(1);
        }
        g.dat_6eacf8 = Some(-1);
        f.c25e5 = true;
    }
    (f, g)
}

/// The "screen 1" block: only with `DAT_006ea98c == 1`. `f1e9c_previous` = `1e9c` read BEFORE being
/// cleared.
pub fn screen1_block(
    mut f: FlagsScreen1,
    dat_6ea98c: i32,
    player: bool,
    dat_6c1aa0: i32,
    f1e9c_previous: bool,
    c513: bool,
) -> FlagsScreen1 {
    if dat_6ea98c != 1 {
        return f;
    }
    if player && threshold_real_screen1(dat_6c1aa0) && !f.c25e5 {
        f.f1e9d = true;
    }
    if f.c25e5 && !c513 {
        if !f1e9c_previous {
            f.f1e9e = true;
        }
        f.f1e9c = true;
        f.c514 = true;
    }
    if c513 {
        f.f1e9d = false;
        f.c514 = false;
        f.f1e9c = false;
        f.c25e5 = false;
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_screen1() {
        let k = 1u32 << 28;
        assert!(screen1_threshold(0, k));
        // x=100*v; m=(x*2^28)>>36 = x>>8
        assert!(screen1_threshold(5, k)); // 500>>8 = 1
        assert!(!screen1_threshold(10_000, k)); // 1e6>>8 = 3906
        assert!(screen1_threshold(-10_000, k)); // -3907 < 600
    }

    #[test]
    fn screen1_real_threshold() {
        assert!(threshold_real_screen1(179));
        assert!(threshold_real_screen1(-179));
        assert!(!threshold_real_screen1(180));
        assert!(threshold_real_screen1(-181));
        let z = FlagsScreen1::default();
        assert!(screen1_block(z, 1, true, 10, false, false).f1e9d);
        assert!(!screen1_block(z, 1, false, 10, false, false).f1e9d);
        assert!(!screen1_block(z, 1, true, 500, false, false).f1e9d);
    }

    #[test]
    fn end_without_condition() {
        let z = FlagsScreen1::default();
        let (f, g) = end_block(z, false, false, false, 2, false);
        assert_eq!(f, z);
        assert_eq!(g, GlobalEnd::default());
    }

    #[test]
    fn end_21cc_negative() {
        let z = FlagsScreen1::default();
        let (f, g) = end_block(z, true, true, false, 2, false);
        assert!(f.c514 && f.c25e5);
        assert_eq!(g, GlobalEnd::default());
        let (f, g) = end_block(z, true, true, true, 2, false);
        assert_eq!(f, z);
        assert_eq!(g, GlobalEnd::default());
    }

    #[test]
    fn branch_end_else() {
        let z = FlagsScreen1::default();
        let (f, g) = end_block(z, true, false, false, 2, false);
        assert!(f.c25e5 && !f.c514);
        assert!(g.to_game && g.abandon_player);
        assert_eq!((g.dat_6eacf8, g.dat_4bd998), (Some(-1), Some(1)));
        let (f, g) = end_block(z, true, false, true, 1, true);
        assert!(f.c25e5);
        assert!(g.to_game && !g.abandon_player);
        assert_eq!((g.dat_6eacf8, g.dat_4bd998), (Some(-1), None));
    }

    #[test]
    fn ignored_screen1_if_6ea98c_different_1() {
        let dirty = FlagsScreen1 {
            f1e9c: true,
            f1e9d: false,
            f1e9e: false,
            c514: false,
            c25e5: true,
        };
        assert_eq!(screen1_block(dirty, 2, true, 10, false, false), dirty);
        assert_eq!(screen1_block(dirty, 2, true, 10, false, true), dirty);
        let z = FlagsScreen1::default();
        assert_eq!(screen1_block(z, 0, true, 10, false, false), z);
    }

    #[test]
    fn branch_screen1() {
        let z = FlagsScreen1::default();
        let c = FlagsScreen1 { c25e5: true, ..z };
        assert!(!screen1_block(c, 1, true, 10, false, false).f1e9d);
        let r = screen1_block(c, 1, false, 0, false, false);
        assert!(r.f1e9e && r.f1e9c && r.c514 && r.c25e5);
        let r = screen1_block(c, 1, false, 0, true, false);
        assert!(!r.f1e9e && r.f1e9c && r.c514);
        let dirty = FlagsScreen1 {
            f1e9c: true,
            f1e9d: true,
            f1e9e: true,
            c514: true,
            c25e5: true,
        };
        let r = screen1_block(dirty, 1, true, 10, false, true);
        assert_eq!(r, FlagsScreen1 { f1e9e: true, ..z });
    }

    #[test]
    fn filter_check() {
        // 2500>0 e 262c>=0 → X = 21b8
        assert_eq!(filter_2654(0, 1, 0, 0, 100), 50);
        // 2500<1, 262c>-2 → 0
        assert_eq!(filter_2654(10, 0, 0, 5, 100), 5);
        assert_eq!(filter_2654(10, 5, -1, 5, 100), 5);
        // 262c=-2, 2500==0, 24f8>0 → X
        assert_eq!(filter_2654(0, 0, -2, 1, 100), 50);
        assert_eq!(filter_2654(0, 0, -2, 0, 100), 0);
        assert_eq!(filter_2654(0, -1, -2, 9, 100), 0);
        assert_eq!(filter_2654(0, 3, -5, 9, 100), 0);
        assert_eq!(filter_2654(-3, 0, 0, 0, 0), -2);
    }

    #[test]
    fn recovery_check() {
        assert!(recovery_25e4_height(0, 0x2e5, 0));
        assert!(!recovery_25e4_height(1, 0x2e5, 0));
        assert!(!recovery_25e4_height(0, 0x2e5, 1));
        assert!(recovery_25e4_height(-1, 0x2e4, 0));
        assert!(!recovery_25e4_height(0, 0x2e4, 0));
        assert!(recovery_25e4_stuck(0xb4, false, 1, 0));
        assert!(recovery_25e4_stuck(0xb4, false, 0, 1));
        assert!(!recovery_25e4_stuck(0xb3, false, 4, 0));
        assert!(!recovery_25e4_stuck(0xb4, true, 4, 0));
        assert!(!recovery_25e4_stuck(0xb4, false, 0, 0));
    }

    #[test]
    fn boundary_wheel_angle() {
        assert_eq!(wheel_angle(0, 0), 0);
        assert_eq!(wheel_angle(0, 64), 0x1000 - 1); // −1 → +0x1000
        assert_eq!(wheel_angle(0x1000, 0), 0x1000);
        assert_eq!(wheel_angle(0x1000, -64), 1); // 0x1001 → 1
        assert_eq!(wheel_angle(5, 5 << 6), 0);
        assert_eq!(wheel_angle(0, -1), 1);
    }

    #[test]
    fn filter_equals_to_branch_inline_in_boundaries() {
        fn old(brake: i32, thr: i32, speed: i32, ant: i32) -> i32 {
            let x = if brake < 1 || speed < 0 {
                if speed >= -1 || brake != 0 || thr < 1 {
                    0
                } else {
                    speed
                }
            } else {
                speed
            };
            (x + ant) >> 1
        }
        for brake in [-1, 0, 1] {
            for thr in [-1, 0, 1] {
                for speed in [i32::MIN, -3, -2, -1, 0, 1, i32::MAX] {
                    for ant in [-7, 0, 9] {
                        if speed == i32::MAX || speed == i32::MIN {
                            continue;
                        }
                        assert_eq!(
                            filter_2654(ant, brake, speed, thr, speed),
                            old(brake, thr, speed, ant),
                            "{brake} {thr} {speed} {ant}"
                        );
                    }
                }
            }
        }
    }
}
