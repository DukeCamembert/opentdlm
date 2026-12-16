//! Wheel effects (smoke and splashes) of `CarUpdateBodyPlayer` (`0x43a6a0`). Pure functions: the
//! draw (`RandModulo`) is a parameter.

fn point(
    off: [i32; 3],
    base: [i32; 3],
    draw: [i32; 3],
    m: &[i16; 9],
    pos: [i32; 3],
) -> [i32; 3] {
    let l = [
        off[0].wrapping_add(draw[0]),
        0i32.wrapping_add(draw[1]),
        0i32.wrapping_add(draw[2]),
    ];
    let l = [
        base[0].wrapping_add(l[0]),
        base[1].wrapping_add(l[1]),
        base[2].wrapping_add(l[2]),
    ];
    // Sum of the products and only then `>> 12` (not per term).
    let g = |i: usize| i32::from(m[i]);
    let line = |a: usize| {
        g(a).wrapping_mul(l[0])
            .wrapping_add(g(a + 1).wrapping_mul(l[1]))
            .wrapping_add(g(a + 2).wrapping_mul(l[2]))
            >> 12
    };
    let r = [line(0), line(3), line(6)];
    [
        r[0].wrapping_add(pos[0] >> 6),
        r[1].wrapping_add(pos[1] >> 6),
        r[2].wrapping_add(pos[2] >> 6),
    ]
}

/// Smoke: `(base0-100+s0, base1+s1, base2+s2)` rotated by `matrix` (`>>12`) plus `pos >> 6`.
pub fn smoke_point(
    base: [i32; 3],
    draw: [i32; 3],
    matrix: &[i16; 9],
    pos_shift6: [i32; 3],
) -> [i32; 3] {
    point([-100, 0, 0], base, draw, matrix, pos_shift6)
}

/// Splash: offsets `-0x32, 0, 0`; `draw` = `RandModulo(100), (0x32), (0x32)`.
pub fn splash_point(
    base: [i32; 3],
    draw: [i32; 3],
    matrix: &[i16; 9],
    pos_shift6: [i32; 3],
) -> [i32; 3] {
    point([-0x32, 0, 0], base, draw, matrix, pos_shift6)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];

    #[test]
    fn identity_smoke() {
        // x=1000-100+50=950, y=2000+10=2010, z=3000+20=3020; pos>>6: 640>>6=10
        let p = smoke_point([1000, 2000, 3000], [50, 10, 20], &ID, [640, 128, -64]);
        assert_eq!(p, [960, 2012, 3019]);
    }

    #[test]
    fn rotation_smoke() {
        let m: [i16; 9] = [0, -4096, 0, 4096, 0, 0, 0, 0, 4096];
        // local = (100-100+0, 200+0, 300) = (0,200,300)
        let p = smoke_point([100, 200, 300], [0, 0, 0], &m, [0, 0, 0]);
        assert_eq!(p, [-200, 0, 300]);
    }

    #[test]
    fn sum_before_displacement() {
        let m: [i16; 9] = [2048, 2048, 0, 0, 4096, 0, 0, 0, 4096];
        let p = smoke_point([101, 1, 0], [0, 0, 0], &m, [0, 0, 0]);
        assert_eq!(p[0], 1);
    }

    #[test]
    fn identity_splash() {
        // x=500-50+30=480, y=100+5=105, z=200+7=207
        let p = splash_point([500, 100, 200], [30, 5, 7], &ID, [64, 0, 0]);
        assert_eq!(p, [481, 105, 207]);
    }
}
