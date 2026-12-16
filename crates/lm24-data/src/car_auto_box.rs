//! Automatic gearbox (`car+0x25d0`/`0x2520`, `CarUpdateBodyPlayer` 0x43a6a0, branch `DAT_006c1a74 <
//! 1`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxInput {
    pub c25d0: i32,
    pub gear_2520: i32,
    pub rpm_2524: i32,
    pub c2150: i32,
    pub c209c: i32,
    pub c2190: i32,
    pub c20e4: i32,
    /// `car+0x2120+g*4`
    pub tab_2120: [i32; 8],
    /// `car+0x211c+g*4`
    pub tab_211c: [i32; 8],
    /// `car+0x2124+g*4`
    pub tab_2124: [i32; 8],
    pub dat_6c1a74: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxOutput {
    pub c25d0: i32,
    pub gear_2520: i32,
    pub f251d: bool,
}

fn idx(t: &[i32; 8], g: i32) -> i32 {
    usize::try_from(g)
        .ok()
        .and_then(|i| t.get(i))
        .copied()
        .unwrap_or(0)
}

/// `x / y + ((x % y) >> 31)`, the compiler's division; `y == 0` gives 0.
fn div_c(x: i32, y: i32) -> i32 {
    if y == 0 {
        return 0;
    }
    x.wrapping_div(y).wrapping_add(x.wrapping_rem(y) >> 31)
}

pub fn box_step(e: &BoxInput) -> BoxOutput {
    let mut s = BoxOutput {
        c25d0: e.c25d0,
        gear_2520: e.gear_2520,
        f251d: false,
    };
    if e.c25d0 != 0 {
        s.c25d0 = if e.c25d0 < 1 {
            e.c25d0 + 1
        } else {
            e.c25d0 - 1
        };
        return s;
    }
    if e.c2150 == 0 {
        return s;
    }
    let g = e.gear_2520;
    let rpm = e.rpm_2524;
    let mut new;
    if rpm < 0x2ef {
        new = 1;
    } else {
        new = g;
        if g > 1 {
            let x = e.c20e4.wrapping_sub(800).wrapping_mul(idx(&e.tab_2120, g));
            if div_c(x, rpm) > idx(&e.tab_211c, g) {
                new = g - 1;
            }
        }
    }
    if rpm >= e.c209c
        && g > 0
        && g < 6
        && idx(&e.tab_2124, g) > 100
        && e.c2190 < 0x97
        && e.dat_6c1a74 < -10
    {
        new = g + 1;
    }
    if new != g {
        s.c25d0 = if new < g || g < 1 { 6 } else { -6 };
        s.gear_2520 = new;
        s.f251d = true;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> BoxInput {
        BoxInput {
            c25d0: 0,
            gear_2520: 3,
            rpm_2524: 5000,
            c2150: 1,
            c209c: 99999,
            c2190: 0,
            c20e4: 1800,
            tab_2120: [10; 8],
            tab_211c: [1_000_000; 8],
            tab_2124: [200; 8],
            dat_6c1a74: 0,
        }
    }

    #[test]
    fn without_swap() {
        let s = box_step(&base());
        assert_eq!(
            s,
            BoxOutput {
                c25d0: 0,
                gear_2520: 3,
                f251d: false
            }
        );
    }

    #[test]
    fn go_down_per_low_rpm() {
        let mut e = base();
        e.rpm_2524 = 0x2ee;
        let s = box_step(&e);
        assert_eq!((s.gear_2520, s.c25d0, s.f251d), (1, 6, true));
    }

    #[test]
    fn go_down_by_threshold() {
        let mut e = base();
        e.tab_211c[3] = 1; // 1000*10/5000 = 2 > 1
        let s = box_step(&e);
        assert_eq!((s.gear_2520, s.c25d0, s.f251d), (2, 6, true));
        e.tab_211c[3] = 2;
        assert!(!box_step(&e).f251d);
    }

    #[test]
    fn compiler_division_with_x_negative_is_rest() {
        let mut e = base();
        e.tab_2120[3] = -1;
        e.tab_211c[3] = -1;
        assert!(!box_step(&e).f251d);
        e.tab_211c[3] = -2;
        assert_eq!(box_step(&e).gear_2520, 2);
        e.tab_211c[3] = 0;
        assert!(!box_step(&e).f251d);
        assert_eq!(div_c(-1000, 5000), -1);
    }

    #[test]
    fn go_up_only_with_negative_dat() {
        let mut e = base();
        e.c209c = 4000;
        assert!(!box_step(&e).f251d);
        e.dat_6c1a74 = -10;
        assert!(!box_step(&e).f251d);
        e.dat_6c1a74 = -11;
        let s = box_step(&e);
        assert_eq!((s.gear_2520, s.c25d0, s.f251d), (4, -6, true));
    }

    #[test]
    fn counter_moves_to_zero() {
        let mut e = base();
        e.c25d0 = 6;
        assert_eq!(box_step(&e).c25d0, 5);
        e.c25d0 = -6;
        let s = box_step(&e);
        assert_eq!((s.c25d0, s.f251d, s.gear_2520), (-5, false, 3));
    }
}
