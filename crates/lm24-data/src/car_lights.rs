//! The car lights of the `.ls`: the `GLARE` command (Car scope, `RunLevelScript` `0x48a430`).
//!
//! Each `GLARE t a b c s` adds a light to the current car: `car+0x1f88[i] = t` (type), `car+0x1fe8
//! + i*8` = 3 × `i16` (local position) and `car+0x1fb8[i] = s` (size); `car+0x1f84` counts the
//! lights. `FUN_004044c0` draws them: type 0 = rear light, type 1 = headlight, types 2/3/4 =
//! another effect.

use std::collections::{BTreeMap, BTreeSet};

use crate::ls::LevelScript;

/// Type 0: rear light (red; only with the camera behind the car).
pub const REAR_KIND: i32 = 0;
/// Type 1: headlight (only with the camera in front of the car).
pub const HEADLIGHT_KIND: i32 = 1;

/// A light of a `GLARE`, as the `.ls` writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlareLight {
    /// `car+0x1f88[i]`: 1st field.
    pub kind: i32,
    /// Fields 2..4: percentages (0..100) on the 3 axes of the body box.
    pub pct: [i32; 3],
    /// `car+0x1fb8[i]`: 5th field.
    pub size: i32,
}

impl GlareLight {
    /// The local position (`car+0x1fe8..`): `((100-a)*min + a*max) / 100` per axis, in `i16`.
    /// `bounds` = `[min x, max x, min y, max y, min z, max z]`.
    pub fn pos_local(&self, bounds: [i16; 6]) -> [i16; 3] {
        let mut p = [0i16; 3];
        for k in 0..3 {
            let (a, b) = (i32::from(bounds[2 * k]), i32::from(bounds[2 * k + 1]));
            let v = ((100 - self.pct[k]) * a + self.pct[k] * b) / 100;
            p[k] = v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        }
        p
    }
}

/// The `GLARE` lines of each model of the `.ls`. The key is the model in upper case (`LMCAR01`); if
/// a model repeats, only the first counts.
pub fn lights_per_model(ls: &LevelScript) -> BTreeMap<String, Vec<GlareLight>> {
    let mut map: BTreeMap<String, Vec<GlareLight>> = BTreeMap::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut current: Option<(String, bool)> = None;
    for c in &ls.commands {
        match c.keyword.as_str() {
            "CAR" => {
                current = c.arg(0).map(|m| {
                    let m = m.to_ascii_uppercase();
                    let new = seen.insert(m.clone());
                    (m, new)
                });
            }
            "GLARE" => {
                let Some((m, true)) = current.as_ref() else {
                    continue;
                };
                let v: Option<Vec<i32>> = (0..5).map(|i| c.arg_i64(i).map(|n| n as i32)).collect();
                if let Some(v) = v {
                    map.entry(m.clone()).or_default().push(GlareLight {
                        kind: v[0],
                        pct: [v[1], v[2], v[3]],
                        size: v[4],
                    });
                }
            }
            _ => {}
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    const LS: &str = "CAR LMCAR01 x\nGLARE 1 8 50 87 140\nGLARE 0 19 60 5 110\nGLARE 2 1 2\n\
                      CAR LMCAR02 y\nGLARE 0 81 60 5 110\nCAR LMCAR01 z\nGLARE 1 1 1 1 1\n";

    #[test]
    fn glare_reads_kind_percentages_and_size_per_model() {
        let m = lights_per_model(&LevelScript::parse(LS));
        let a = &m["LMCAR01"];
        assert_eq!(a.len(), 2, "the short line and the repeated CAR are left out");
        assert_eq!(
            a[0],
            GlareLight {
                kind: 1,
                pct: [8, 50, 87],
                size: 140
            }
        );
        assert_eq!(a[1].kind, REAR_KIND);
        assert_eq!(m["LMCAR02"][0].pct, [81, 60, 5]);
    }

    #[test]
    fn position_interpolates_between_minimum_and_maximum() {
        let l = GlareLight {
            kind: 1,
            pct: [0, 50, 100],
            size: 1,
        };
        assert_eq!(
            l.pos_local([-100, 100, 0, 200, -300, 300]),
            [-100, 100, 300]
        );
        let t = GlareLight {
            kind: 0,
            pct: [19, 60, 5],
            size: 1,
        };
        assert_eq!(t.pos_local([-100, 100, 0, 200, -300, 300])[0], -62);
    }
}
