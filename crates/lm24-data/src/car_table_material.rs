//! Fields of the material table of `CarUpdateBodyPlayer` (`0x4bcf60 + kind*0x60`) and the defaults
//! of the exe.
//!
//! The `.trk` only brings the type index (`+0x03`); the physical values of the `0x60` block come
//! from the `SETMATERIAL` of the `.ls`.

/// The fields `CarUpdateBodyPlayer` reads, by offset in the `0x60` block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyMaterial {
    /// `+0x0c` (`4bcf6c`): grip factor (`>>12`; 0 cancels the spring).
    pub grip_0c: i32,
    /// `+0x10` (`4bcf70`).
    pub friction_10: i32,
    /// `+0x14` (`4bcf74`): coefficient of the lateral limit.
    pub lateral_14: i32,
    /// `+0x18` (`4bcf78`): BF (default 0).
    pub bf_18: i32,
    /// `+0x1c` (`4bcf7c`): E, elasticity (default 0).
    pub e_1c: i32,
    /// `+0x20` (`4bcf80`): amplitude of the roughness.
    pub roughness_20: i32,
    /// `+0x24` (`4bcf84`): friction factor.
    pub friction_24: i32,
    /// `+0x28` (`4bcf88`): `(MaxBF*0x83)>>12` (default 0).
    pub maxbf_28: i32,
    /// `+0x34` (`4bcf94`): threshold of `-vz` for the spring.
    pub threshold_34: i32,
    /// `+0x64` (`4bcfc4`): bool of the conditional branch of token 14 (default false).
    pub bool_64: bool,
    /// `+0x65` (`4bcfc5`): bool (default false).
    pub bool_65: bool,
    /// `+0x66` (`4bcfc6`): byte "counts for `car+0x25e0`".
    pub count_66: bool,
    /// `+0x68`: 17th token of SETMATERIAL, after Others.Out (default 0).
    pub sound_68: i32,
}

impl Default for BodyMaterial {
    /// The defaults written by `RaceLoadTrackAndCars` before loading the track.
    fn default() -> Self {
        Self {
            grip_0c: 0,
            friction_10: 0,
            lateral_14: 0,
            bf_18: 0,
            e_1c: 0,
            roughness_20: 0,
            friction_24: 0,
            maxbf_28: 0,
            threshold_34: 0xbb8,
            bool_64: false,
            bool_65: false,
            count_66: false,
            sound_68: 0,
        }
    }
}

impl BodyMaterial {
    /// Maps a `SETMATERIAL` of the `.ls` to the `0x60` block (`RunLevelScript` `0x48a430`). `None`
    /// if the name gives no type.
    #[must_use]
    pub fn from_ls(m: &crate::ls::Material) -> Option<Self> {
        use crate::car_contacts::elasticity_q12;
        crate::ls_actions::material_kind(&m.name)?;
        let q = |v: f32| elasticity_q12(v) as i32;
        let tail = material_tail(m);
        Some(Self {
            grip_0c: q(m.wheel_friction),
            friction_10: q(m.resistance),
            lateral_14: m.slip,
            bf_18: q(m.body_friction),
            e_1c: q(m.elasticity),
            roughness_20: m.roughness,
            friction_24: q(m.slip_angle_factor),
            maxbf_28: ((elasticity_q12(m.max_friction) * 0x83) >> 12) as i32,
            threshold_34: q(m.normal_threshold),
            bool_64: tail.always,
            bool_65: tail.s,
            count_66: tail.out,
            sound_68: tail.sound,
        })
    }
}

/// `Clouds.Always`, `Others.S`, `Others.Out` taken from the rest of `SETMATERIAL`.
#[derive(Default)]
struct Tail {
    always: bool,
    s: bool,
    out: bool,
    sound: i32,
}

/// Local parser of what follows `NT`: `Skid(On[,R,G,B only if On≠0]) Clouds(Life[,11 fields …])
/// Others(…)`.
fn material_tail(m: &crate::ls::Material) -> Tail {
    let num = |s: &str| s.trim().parse::<f64>().ok();
    let mut toks: Vec<f64> = Vec::new();
    if m.skid.on == 0 {
        toks.extend([m.skid.r, m.skid.g, m.skid.b].map(f64::from));
    }
    for s in &m.extra {
        match num(s) {
            Some(v) => toks.push(v),
            None => return Tail::default(),
        }
    }
    let mut it = toks.into_iter();
    let Some(life) = it.next() else {
        return Tail::default();
    };
    let mut always = false;
    if life > 0.0 {
        let Some(a) = it.nth(10) else {
            return Tail::default();
        };
        always = a != 0.0;
    }
    let (Some(s), Some(out)) = (it.next(), it.next()) else {
        return Tail::default();
    };
    let sound = it.next().map_or(0, |v| v as i32);
    Tail {
        sound,
        always,
        s: s != 0.0,
        out: out != 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_ls_tarmac_is_solid() {
        let ls = crate::ls::LevelScript::parse(
            "SETMATERIAL TARMAC 0.90 0.50 3 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 1 2 3 4\nSETMATERIAL SOLID 0.5 0.25 1 0.1 0.2 8 1.0 1 2 1.0 10.0 0.5 0 0 0 0\n",
        );
        let ms = ls.materials().unwrap();
        let t = BodyMaterial::from_ls(&ms[0]).unwrap();
        assert_ne!(t.grip_0c, 0);
        assert_ne!(t.friction_10, 0);
        assert_eq!(t.lateral_14, 3);
        assert_eq!(t.roughness_20, 64);
        assert_eq!(t.maxbf_28, ((30 * 4096) * 0x83) >> 12);
        assert_ne!(t.threshold_34, 0xbb8);
        let s = BodyMaterial::from_ls(&ms[1]).unwrap();
        assert_ne!(s.grip_0c, 0);
        assert_ne!(s.maxbf_28, 0);
    }

    #[test]
    fn exe_defaults() {
        let m = BodyMaterial::default();
        assert_eq!(m.threshold_34, 3000);
        assert_eq!(
            (
                m.grip_0c,
                m.friction_10,
                m.lateral_14,
                m.roughness_20,
                m.friction_24
            ),
            (0, 0, 0, 0, 0)
        );
        assert!(!m.count_66);
    }

    fn mat(line: &str) -> crate::ls::Material {
        let ls = crate::ls::LevelScript::parse(line);
        ls.materials().unwrap().remove(0)
    }

    #[test]
    fn life_tail_zero() {
        // Skid On=1 with RGB; Life=0; S=1, Out=0
        let m = mat(
            "SETMATERIAL TARMAC 0.9 0.5 3 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 1 2 3 4 0 1 0\n",
        );
        let t = BodyMaterial::from_ls(&m).unwrap();
        assert!(!t.bool_64 && t.bool_65 && !t.count_66);
        let m =
            mat("SETMATERIAL TARMAC 0.9 0.5 3 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 1\n");
        let t = BodyMaterial::from_ls(&m).unwrap();
        assert!(!t.bool_64 && !t.bool_65 && t.count_66);
    }

    #[test]
    fn tail_positive_life() {
        let m = mat("SETMATERIAL TARMAC 0.9 0.5 3 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 1 2 3 4 5 1 2 3 4 5 0 0 0 0 7 1 1 1\n");
        let t = BodyMaterial::from_ls(&m).unwrap();
        assert!(t.bool_64 && t.bool_65 && t.count_66);
    }

    #[test]
    fn sound_68_17_token() {
        let m = mat(
            "SETMATERIAL TARMAC 0.9 0.5 3 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 1 2 3 4 0 1 0 32\n",
        );
        assert_eq!(BodyMaterial::from_ls(&m).unwrap().sound_68, 0x20);
        let m = mat(
            "SETMATERIAL TARMAC 0.9 0.5 3 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 1 2 3 4 0 1 0\n",
        );
        assert_eq!(BodyMaterial::from_ls(&m).unwrap().sound_68, 0);
    }

    #[test]
    fn truncated_tail_does_not_enter_in_panic() {
        let m = mat(
            "SETMATERIAL TARMAC 0.9 0.5 3 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 1 2 3 4 5 1 2 3\n",
        );
        let t = BodyMaterial::from_ls(&m).unwrap();
        assert!(!t.bool_64 && !t.bool_65 && !t.count_66);
    }
}
