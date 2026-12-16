//! Sums per wheel and the power curve of `CarUpdateBodyPlayer` (0x43a6a0), in the original's
//! integer arithmetic.

/// Fields of the 0x60-byte material block (`SETMATERIAL`) used in the sums.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SumMaterial {
    /// `DAT_004bcf6c[idx*0x60]` (WF).
    pub field_6c: i32,
    /// `DAT_004bcf70`.
    pub field_70: i32,
    /// `DAT_004bcf84`.
    pub field_84: i32,
}

/// Result of the sum per wheel (order FL, FR, RL, RR; bits 1/2/4/8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WheelSum {
    /// Total of the 4 wheels.
    pub local_13c: i32,
    /// `local_138` total.
    pub local_138: i32,
    /// Final: the intermediate value (wheels A/B) + the total if `2154 != 0`.
    pub local_140: i32,
    /// Bits of the wheels in contact.
    pub local_134: u32,
    /// Sum of the heights in contact.
    pub local_130: i32,
    /// Sum of `25e8..25f4` of the wheels in contact with their bit in `2108`.
    pub local_128: i32,
    /// Front wheels in contact.
    pub local_12c: i32,
    /// Rear wheels in contact.
    pub local_144: i32,
    /// Accumulated `car+0x530`.
    pub car_530: i32,
}

/// The intermediate value: `2154==2` -> 0; `==0` -> the front sum; otherwise minus the front sum.
pub fn location_140_intermediate(car_2154: i32, local_13c: i32) -> i32 {
    match car_2154 {
        2 => 0,
        0 => local_13c,
        _ => local_13c.wrapping_neg(),
    }
}

/// Sum per wheel (only with `car+0x538 == 0`).
#[allow(clippy::too_many_arguments)]
pub fn sum_per_wheel(
    heights: [i32; 4],
    limit_front: i32,
    limit_behind: i32,
    materials: [SumMaterial; 4],
    car_262c: i32,
    car_2108: u32,
    car_25e8: [i32; 4],
    car_2154: i32,
) -> WheelSum {
    let mut s = WheelSum::default();
    let mut intermediate_check = 0;
    for i in 0..4 {
        let limit = if i < 2 { limit_front } else { limit_behind };
        let bit = 1u32 << i;
        if heights[i] < limit {
            let m = materials[i];
            s.local_13c = s.local_13c.wrapping_add(m.field_6c);
            s.local_138 = s.local_138.wrapping_add(m.field_84);
            s.car_530 = s
                .car_530
                .wrapping_add(0xffffi32.wrapping_sub(car_262c).wrapping_mul(m.field_70) >> 16);
            s.local_134 |= bit;
            if car_2108 & bit != 0 {
                s.local_128 = s.local_128.wrapping_add(car_25e8[i]);
            }
            s.local_130 = s.local_130.wrapping_add(heights[i]);
            if i < 2 {
                s.local_12c += 1;
            } else {
                s.local_144 += 1;
            }
        }
        if i == 1 {
            intermediate_check = location_140_intermediate(car_2154, s.local_13c);
        }
    }
    s.local_140 = if car_2154 != 0 {
        intermediate_check.wrapping_add(s.local_13c)
    } else {
        intermediate_check
    };
    s
}

/// The power curve. `rpm` = `car+0x2524`, `car_20e4` = the peak. `0` if `251b != 0` or `25d0 >= 1`.
pub fn power_curve(car_251b: u8, car_25d0: i32, car_20e4: i32, rpm: i32) -> i32 {
    if car_251b != 0 || car_25d0 >= 1 || car_20e4 == 0 {
        return 0;
    }
    let x = car_20e4;
    let q = 0x100_0000i32.wrapping_div(x);
    let quad = |t: i32| t.wrapping_mul(t) >> 12;
    if rpm < x {
        quad(q.wrapping_mul(rpm) >> 12)
    } else if rpm < x.wrapping_add(500) {
        0x1000
    } else {
        let t = q.wrapping_mul(x.wrapping_mul(2).wrapping_sub(rpm).wrapping_add(500)) >> 12;
        quad(t).max(100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_curve() {
        // x=4096: q=4096. rpm=2048 -> t=2048 -> 2048*2048>>12=1024.
        assert_eq!(power_curve(0, 0, 4096, 2048), 1024);
        assert_eq!(power_curve(0, 0, 4096, 4096), 0x1000);
        assert_eq!(power_curve(0, 0, 4096, 4595), 0x1000);
        // rpm=4596: (8192-4596+500)=4096 -> t=4096 -> 4096.
        assert_eq!(power_curve(0, 0, 4096, 4596), 4096);
        assert_eq!(power_curve(0, 0, 4096, 8692), 100);
        assert_eq!(power_curve(1, 0, 4096, 2048), 0);
        assert_eq!(power_curve(0, 1, 4096, 2048), 0);
    }

    #[test]
    fn curve_truncated_division() {
        // x=3000: q=5592 (5592.4). rpm=1000: 5592000>>12=1365; 1365^2=1863225>>12=454.
        assert_eq!(power_curve(0, 0, 3000, 1000), 454);
    }

    fn mat(a: i32, b: i32, c: i32) -> SumMaterial {
        SumMaterial {
            field_6c: a,
            field_70: b,
            field_84: c,
        }
    }

    #[test]
    fn intermediate_check() {
        assert_eq!(location_140_intermediate(2, 7), 0);
        assert_eq!(location_140_intermediate(0, 7), 7);
        assert_eq!(location_140_intermediate(1, 7), -7);
    }

    #[test]
    fn two_sum_of_front() {
        let m = [mat(10, 0, 1), mat(20, 0, 2), mat(40, 0, 4), mat(80, 0, 8)];
        let s = sum_per_wheel([50, 60, 500, 500], 100, 100, m, 0, 0xf, [1, 2, 4, 8], 1);
        assert_eq!((s.local_13c, s.local_138, s.local_134), (30, 3, 3));
        assert_eq!(
            (s.local_130, s.local_128, s.local_12c, s.local_144),
            (110, 3, 2, 0)
        );
        assert_eq!(s.local_140, 0);
        let s0 = sum_per_wheel([50, 60, 500, 500], 100, 100, m, 0, 0xf, [1, 2, 4, 8], 0);
        assert_eq!(s0.local_140, 30);
        let s2 = sum_per_wheel([50, 60, 500, 500], 100, 100, m, 0, 0xf, [1, 2, 4, 8], 2);
        assert_eq!(s2.local_140, 30);
    }

    #[test]
    fn four_sum_and_530() {
        let m = [mat(1, 0x10000, 1); 4];
        let s = sum_per_wheel([0; 4], 10, 10, m, 0xfff0, 0b0101, [5, 6, 7, 8], 0);
        assert_eq!(
            (s.local_13c, s.local_134, s.local_12c, s.local_144),
            (4, 0xf, 2, 2)
        );
        assert_eq!(s.car_530, 60);
        assert_eq!(s.local_128, 5 + 7);
        assert_eq!(s.local_140, 2);
    }

    #[test]
    fn without_contact() {
        let s = sum_per_wheel(
            [100; 4],
            100,
            100,
            [SumMaterial::default(); 4],
            0,
            0xf,
            [9; 4],
            0,
        );
        assert_eq!(s, WheelSum::default());
    }
}
