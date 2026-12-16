//! Height and material per wheel (`CarUpdateBodyPlayer`). The 4 wheels repeat the pattern with
//! other offsets/limits, which are parameters here.

/// Fields of the material table (`0x4bcf6c + mat·0x60` etc.) used here. `Default` = all 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MaterialFields {
    /// `+0x00` (WF): 0 ⇒ no grip.
    pub wf: i32,
    /// `+0x14` (`0x4bcf80`): base roughness.
    pub roughness: i32,
    /// `+0x28` (`0x4bcf94`): threshold of the slope cosine.
    pub threshold: i32,
}

/// Triangle under the wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Triangle {
    /// Y of the rotated normal.
    pub y_rotated_normal: i32,
    /// byte +3 of the block pointed to by `+0x10` of the record.
    pub material: i8,
}

/// The row of `table` for material `m` (the signed `char` `+3` of the face): outside the table it
/// returns the default.
pub fn material_fields(table: &[MaterialFields], m: i8) -> MaterialFields {
    usize::try_from(m)
        .ok()
        .and_then(|i| table.get(i))
        .copied()
        .unwrap_or_default()
}

pub struct Input<'a> {
    pub triangle: Option<Triangle>,
    /// `i16` in `wheel+0x134`.
    pub wheel_134: i16,
    /// Local y, from `FUN_00448ab0`.
    pub y_local: i32,
    /// Lower limit.
    pub inf_limit: i32,
    /// Upper limit.
    pub sup_limit: i32,
    /// `car+0x262c`.
    pub car_262c: i32,
    /// Material table, indexed by the material (`i8`).
    pub table: &'a dyn Fn(i8) -> MaterialFields,
    /// `DAT_006fb76c * 0x1000 < car+0x2700` (offset of the wheel).
    pub flag_extra: bool,
    /// `car+0x20 + car+0x18` (summed by the caller).
    pub car_20_more_18: i32,
    /// `car+0x25e8` (of the wheel).
    pub state_25e8: i32,
    /// `car+0x25fc` (of the wheel).
    pub flag_25fc: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    /// `local_fc`.
    pub height: i32,
    /// For `wheel+0x24`.
    pub local_ec: i32,
    pub material: i32,
    pub flag_25fc: u8,
    pub state_25e8: i32,
    /// Final (= `height`, only when there is a triangle).
    pub y_local: i32,
}

pub fn height_and_material(e: &Input) -> Output {
    let Some(t) = e.triangle else {
        return Output {
            height: 0x7fff,
            local_ec: e.inf_limit,
            material: 0,
            flag_25fc: 1,
            state_25e8: e.state_25e8,
            y_local: e.y_local,
        };
    };
    let r134 = e.wheel_134 as i32;
    let ivar44 = r134.wrapping_add(e.y_local >> 6);
    let mut local_54 = (e.sup_limit.wrapping_sub(r134))
        .wrapping_mul(0x40)
        .wrapping_sub(e.y_local);
    let mut local_ec = if ivar44 < e.inf_limit {
        e.inf_limit
    } else if ivar44 <= e.sup_limit {
        ivar44
    } else {
        e.sup_limit
    };
    let mat = t.material;
    let fields = (e.table)(mat);
    let abs = e.car_262c.wrapping_abs();
    let mut f0: i32 = if mat == 9 || mat == 1 {
        (abs >> 4).wrapping_add(0x80)
    } else if mat == 0xb {
        (abs >> 5).wrapping_add(0x80)
    } else {
        fields.roughness
    };
    if e.flag_extra {
        f0 = f0.wrapping_add(0x200);
    }
    if f0 != 0 {
        let mut f8 = f0.wrapping_mul(2).wrapping_sub(1) & e.car_20_more_18;
        if f0 < f8 {
            f8 = f0.wrapping_mul(2).wrapping_sub(f8);
        }
        local_54 = local_54.wrapping_sub(f8);
        local_ec = local_ec.wrapping_sub(f8 >> 6);
    }
    let mut state = e.state_25e8;
    let (height, flag) = if t.y_rotated_normal.wrapping_neg() < fields.threshold || fields.wf == 0 {
        (state.max(local_54), 0)
    } else {
        if e.flag_25fc == 0 {
            state = local_54;
        }
        (local_54, 1)
    };
    Output {
        height,
        local_ec,
        material: mat as i32,
        flag_25fc: flag,
        state_25e8: state,
        y_local: height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(m: i8) -> MaterialFields {
        match m {
            2 => MaterialFields {
                wf: 0,
                roughness: 0x10,
                threshold: 3000,
            },
            3 => MaterialFields {
                wf: 5,
                roughness: 0,
                threshold: 3000,
            },
            _ => MaterialFields {
                wf: 5,
                roughness: 0x10,
                threshold: 3000,
            },
        }
    }

    fn base(mat: i8, yn: i32) -> Input<'static> {
        Input {
            triangle: Some(Triangle {
                y_rotated_normal: yn,
                material: mat,
            }),
            wheel_134: 10,
            y_local: 640,
            inf_limit: 0,
            sup_limit: 100,
            car_262c: -0x400,
            table: &tab,
            flag_extra: false,
            car_20_more_18: 0xffff,
            state_25e8: 50,
            flag_25fc: 0,
        }
    }

    #[test]
    fn material_fields_outside_table_is_zero() {
        let t = [tab(0), tab(3)];
        assert_eq!(material_fields(&t, 1).wf, 5);
        assert_eq!(material_fields(&t, 1).roughness, 0);
        assert_eq!(material_fields(&t, 2), MaterialFields::default());
        assert_eq!(material_fields(&t, -1), MaterialFields::default());
    }

    #[test]
    fn without_triangle() {
        let mut e = base(0, 0);
        e.triangle = None;
        let s = height_and_material(&e);
        assert_eq!((s.height, s.material, s.flag_25fc), (0x7fff, 0, 1));
    }

    #[test]
    fn material_roughness() {
        // f0 = 0x400>>4 + 0x80 = 0xc0 ; f8 = 0x17f & 0xffff = 0x17f > f0 -> 0x180-0x17f = 1
        let s = height_and_material(&base(9, -4000));
        // local_54 = (100-10)*64 - 640 = 5120 ; -1 ; ec = 10+10=20 - 0
        assert_eq!(s.height, 5119);
        assert_eq!(s.local_ec, 20);
        let s1 = height_and_material(&base(1, -4000));
        assert_eq!(s1.height, 5119);
        // 0xb: f0 = 0x20+0x80 = 0xa0; f8 = 0x13f; >f0 -> 0x140-0x13f = 1
        assert_eq!(height_and_material(&base(0xb, -4000)).height, 5119);
        let mut e = base(0xb, -4000);
        e.car_20_more_18 = 0x30;
        // f8 = 0x13f & 0x30 = 0x30 ; local_54 = 5120-0x30; ec = 20-0
        let s = height_and_material(&e);
        assert_eq!(s.height, 5120 - 0x30);
        assert_eq!(s.local_ec, 20);
    }

    #[test]
    fn f0_zero() {
        let s = height_and_material(&base(3, -4000));
        assert_eq!(s.height, 5120);
        assert_eq!(s.local_ec, 20);
    }

    #[test]
    fn without_grip() {
        let s = height_and_material(&base(2, -4000));
        assert_eq!(s.flag_25fc, 0);
        assert!(s.height >= 50);
        let mut e = base(3, -2999);
        e.state_25e8 = 9999;
        let s = height_and_material(&e);
        assert_eq!((s.height, s.flag_25fc, s.state_25e8), (9999, 0, 9999));
    }

    #[test]
    fn with_grip_saves_only_if_flag_zero() {
        let s = height_and_material(&base(3, -3000));
        assert_eq!((s.flag_25fc, s.state_25e8, s.height), (1, 5120, 5120));
        let mut e = base(3, -3000);
        e.flag_25fc = 1;
        let s = height_and_material(&e);
        assert_eq!((s.flag_25fc, s.state_25e8, s.height), (1, 50, 5120));
    }
}
