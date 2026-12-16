//! The engine sound per car (`FUN_0047d270`, `lemans.exe`).
//!
//! - `SAMPLESET n` of the `CAR` in `lmcars.ls` goes to `car+0x2658`;
//! - the `.trk` brings the sample table (`u32 S` + `S × 20 B`, `0x429a50`) to `0x4b1078`;
//! - set `n` = samples `3n`, `3n+1`, `3n+2` (3 voices), whose volume depends on the rpm band and
//!   the throttle, and whose pitch follows the rpm.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::ls::LevelScript;

/// Each set (`SAMPLESET`) is 3 consecutive samples: `n·3`, `n·3+1`, `n·3+2`.
pub const SAMPLES_PER_SET: usize = 3;
/// The floor of the pitch: `0xac4` = 2756 Hz (`0x47d912`/`0x47d91a`).
pub const PITCH_MINIMUM: i32 = 0xac4;
/// Bytes of each record of the sample table (`FUN_00429a50`).
pub const BYTES_PER_RECORD: usize = 20;
/// The game refuses more than 200 samples (`"Too many samples"`, `0x429a73`).
pub const SAMPLE_MAXIMUM: usize = 200;
/// The bytes left after the sample block at the end of the `.trk` (353 in all 14).
pub const TRK_BYTES_FINALS: usize = 353;
/// The "1.0" of the volumes/crossfades of `FUN_0047d270` (`0x1000`).
pub const FULL: i32 = 0x1000;
/// Default `L_a` (`car+0x21a8`, `0x1770` = 6000 rpm; `FUN_00489240` `0x489927`).
pub const L_BYING_DEFAULT: i32 = 0x1770;

/// A 20 B record of the sample table (`DAT_004b1078`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleRecord {
    /// `+0x00` — o *offset* do WAV no `LeMans.sam`.
    pub offset: u32,
    /// `+0x04`: the gain (maximum volume of the voice; 3000..16384).
    pub gain: i32,
    /// `+0x08`: the slope of the pitch.
    pub slope: i32,
    /// `+0x0c` — a base do pitch.
    pub base: i32,
    /// `+0x10`: the size of the WAV (not read by `FUN_0047d270`).
    pub size: u32,
}

/// The sample table at the end of the `.trk`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SampleTable {
    /// The `S` records.
    pub records: Vec<SampleRecord>,
}

fn u32_in(b: &[u8], o: usize) -> Option<u32> {
    let s = b.get(o..o + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

impl SampleTable {
    /// Reads the table from the end of a `.trk` (or from its last stretch, ≥ 4,357 B): `u32 S` + `S
    /// × 20 B` + [`TRK_BYTES_FINALS`]. `None` if it does not fit.
    pub fn from_trk_end(end: &[u8]) -> Option<Self> {
        let len = end.len();
        for s in 1..=SAMPLE_MAXIMUM {
            let body = 4 + BYTES_PER_RECORD * s;
            let Some(start) = len.checked_sub(TRK_BYTES_FINALS + body) else {
                break;
            };
            // `S` matches and the 1st record points to offset 0 of the `.sam` (true in the 14
            // tracks).
            if u32_in(end, start)? as usize != s || u32_in(end, start + 4)? != 0 {
                continue;
            }
            let records = (0..s)
                .map(|i| {
                    let o = start + 4 + BYTES_PER_RECORD * i;
                    Some(SampleRecord {
                        offset: u32_in(end, o)?,
                        gain: u32_in(end, o + 4)? as i32,
                        slope: u32_in(end, o + 8)? as i32,
                        base: u32_in(end, o + 12)? as i32,
                        size: u32_in(end, o + 16)?,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            return Some(SampleTable { records });
        }
        None
    }

    /// Opens a `.trk` and reads the table (only reads the last stretch of the file).
    pub fn open_trk(path: &Path) -> Option<Self> {
        let mut f = std::fs::File::open(path).ok()?;
        let len = f.metadata().ok()?.len();
        let want = (4 + BYTES_PER_RECORD * SAMPLE_MAXIMUM + TRK_BYTES_FINALS) as u64;
        let from = len.saturating_sub(want);
        f.seek(SeekFrom::Start(from)).ok()?;
        let mut end = Vec::new();
        f.read_to_end(&mut end).ok()?;
        Self::from_trk_end(&end)
    }

    /// The table of track `track` (`Data\<track>\<track>.trk`) or, without a track (or if it
    /// fails), of the 1st `track*` that has it: the block is the same in all.
    pub fn from_data_folder(data: &Path, track: Option<&str>) -> Option<Self> {
        if let Some(p) = track {
            let t = Self::open_trk(&data.join(p).join(format!("{p}.trk")));
            if t.is_some() {
                return t;
            }
        }
        let mut folders: Vec<_> = std::fs::read_dir(data)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.to_ascii_lowercase().starts_with("track"))
            })
            .collect();
        folders.sort();
        folders.iter().find_map(|d| {
            let n = d.file_name()?.to_str()?;
            Self::open_trk(&d.join(format!("{n}.trk")))
        })
    }

    /// The record of the sample `id`.
    pub fn record(&self, id: usize) -> Option<&SampleRecord> {
        self.records.get(id)
    }
}

/// The 3 sample `id`s of set `SAMPLESET = n` (`n·3 .. n·3+2`).
pub fn set_ids(set: u8) -> [usize; SAMPLES_PER_SET] {
    let s = set as usize * SAMPLES_PER_SET;
    [s, s + 1, s + 2]
}

/// The `SAMPLESET` of each model of `lmcars.ls` (`CAR <model>` followed by `SAMPLESET n`, handler
/// `0x48bdfe` of `FUN_0048a430`).
pub fn sets_per_model(ls: &LevelScript) -> BTreeMap<String, u8> {
    let mut map = BTreeMap::new();
    let mut current: Option<String> = None;
    for c in &ls.commands {
        match c.keyword.as_str() {
            "CAR" => current = c.arg(0).map(|m| m.to_ascii_uppercase()),
            "SAMPLESET" => {
                if let (Some(m), Some(n)) = (current.as_ref(), c.arg_i64(0)) {
                    map.entry(m.clone()).or_insert(n as u8);
                }
            }
            _ => {}
        }
    }
    map
}

/// `L_d` (`car+0x21a0`) = 1500 rpm (`FUN_00489240` `0x489909`), the same for all cars.
pub const L_D: i32 = 0x5dc;
/// `L_c` (`car+0x21a4`) = 1800 rpm (`0x489913`).
pub const L_C: i32 = 0x708;
/// `L_b` (`car+0x21ac`) = 2000 rpm (`0x48991d`).
pub const L_B: i32 = 0x7d0;
/// `L_a` (`car+0x21a8`) = 6000 rpm (`0x489927`).
pub const L_A: i32 = L_BYING_DEFAULT;

/// The rpm thresholds of the volume bands (`car+0x21a0/a4/ac/a8`): constants of `CarInit`
/// (`FUN_00489240`), the same for all cars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegimeThresholds {
    /// `car+0x21a8`.
    pub l_a: i32,
    /// `car+0x21ac`.
    pub l_b: i32,
    /// `car+0x21a4`.
    pub l_c: i32,
    /// `car+0x21a0`.
    pub l_d: i32,
}

impl Default for RegimeThresholds {
    fn default() -> Self {
        RegimeThresholds {
            l_a: L_A,
            l_b: L_B,
            l_c: L_C,
            l_d: L_D,
        }
    }
}

/// The equal power curve `T[i]`: the reciprocal table `DAT_004b2184` that `FUN_004533d0` builds at
/// startup.
pub fn equal_power_curve(index: i32) -> i32 {
    crate::car_sim::recip_table(index.clamp(0, FULL) as u32)
}

/// The equal power crossfade (`0x47d7e6`, `0x47d894`): `x` is the part of the upper voice and `y`
/// that of the lower one; `c = T[(y² + x²) >> 12]`.
fn equal_power_pair(y: i32, x: i32) -> (i32, i32) {
    let (y, x) = (y as i64, x as i64);
    let c = equal_power_curve(((y * y + x * x) >> 12) as i32) as i64;
    (((y * c) >> 12) as i32, ((c * x) >> 12) as i32)
}

/// The volume of the 3 voices and whether voice 2 is emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineMix {
    /// Volume of each voice (0 .. its gain).
    pub volumes: [i32; 3],
    /// Voice 2 is only emitted if `v0 == 0` (voices 0 and 1 are always emitted, even at volume 0).
    pub emit_voice2: bool,
}

/// The volume of the 3 voices by rpm band and throttle (`FUN_0047d270`). With `rpm == 0` or
/// `live_engine == false` (`car+0x2090 ≤ 0`) all are 0.
pub fn voice_volumes(
    rpm: i32,
    throttle: i32,
    gains: [i32; 3],
    l: &RegimeThresholds,
    live_engine: bool,
) -> EngineMix {
    let nothing = EngineMix {
        volumes: [0; 3],
        emit_voice2: true,
    };
    if !live_engine || rpm == 0 {
        return nothing;
    }
    let [g0, g1, g2] = gains;
    let (mut v0, mut v1, mut v2) = (0i32, 0i32, 0i32);
    if rpm > l.l_a && throttle > 0xfff {
        v2 = g2;
    } else if rpm > l.l_b {
        let strip = (l.l_a - l.l_b).max(1) as i64;
        let cut = FULL as i64 - (l.l_a as i64 - rpm as i64) * FULL as i64 / strip;
        let x = (throttle as i64).min(cut).clamp(0, FULL as i64) as i32;
        let (y_c, x_c) = equal_power_pair(FULL - x, x);
        v1 = ((y_c as i64 * g1 as i64) >> 12) as i32;
        v2 = ((x_c as i64 * g2 as i64) >> 12) as i32;
    } else if rpm >= l.l_c {
        v1 = g1;
    } else if rpm < l.l_d {
        v0 = g0;
    } else {
        let strip = (l.l_c - l.l_d).max(1) as i64;
        let y = ((l.l_c - rpm) as i64 * FULL as i64 / strip) as i32;
        let x = ((rpm - l.l_d) as i64 * FULL as i64 / strip) as i32;
        let (y_c, x_c) = equal_power_pair(y, x);
        v0 = ((y_c as i64 * g0 as i64) >> 12) as i32;
        v1 = ((x_c as i64 * g1 as i64) >> 12) as i32;
    }
    let emit_voice2 = v0 == 0;
    if !emit_voice2 {
        v2 = 0;
    }
    EngineMix {
        volumes: [v0, v1, v2],
        emit_voice2,
    }
}

/// Engine frequency (FUN_0047d270): `max(2756, |rpm|*slope/c20e0 + base)`, integer division
/// truncated towards zero; `c20e0 == 0` returns the floor.
pub fn engine_frequency(rpm: i32, slope: i32, base: i32, c20e0: i32) -> i32 {
    if c20e0 == 0 {
        return PITCH_MINIMUM;
    }
    let raw = (rpm.unsigned_abs() as i64 * slope as i64) / c20e0 as i64 + base as i64;
    raw.clamp(PITCH_MINIMUM as i64, i32::MAX as i64) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_engine_frequency() {
        assert_eq!(engine_frequency(0, 100, 5000, 7000), 5000);
        assert_eq!(engine_frequency(-7000, 100, 5000, 7000), 5100);
        assert_eq!(engine_frequency(7000, 100, 5000, 7000), 5100);
        assert_eq!(engine_frequency(7000, 100, 5000, 0), PITCH_MINIMUM);
        assert_eq!(engine_frequency(0, 100, 1000, 7000), PITCH_MINIMUM);
    }

    fn synthetic_trk(s: usize) -> Vec<u8> {
        let mut b = vec![0xAAu8; 300];
        b.extend((s as u32).to_le_bytes());
        for i in 0..s {
            let o = [
                i as u32 * 1000,
                3000 + i as u32,
                20_000 + i as u32,
                1_000 + i as u32,
                99,
            ];
            for v in o {
                b.extend(v.to_le_bytes());
            }
        }
        b.extend(vec![0x55u8; TRK_BYTES_FINALS]);
        b
    }

    #[test]
    fn table_exits_from_trk_end() {
        let t = SampleTable::from_trk_end(&synthetic_trk(56)).expect("table");
        assert_eq!(t.records.len(), 56);
        assert_eq!(t.records[0].offset, 0);
        let r = t.record(4).unwrap();
        assert_eq!(
            (r.offset, r.gain, r.slope, r.base, r.size),
            (4000, 3004, 20_004, 1_004, 99)
        );
        assert!(SampleTable::from_trk_end(&[0u8; 100]).is_none());
    }

    #[test]
    fn set_are_three_consecutive_samples() {
        assert_eq!(set_ids(0), [0, 1, 2]);
        assert_eq!(set_ids(4), [12, 13, 14]);
        assert_eq!(set_ids(8), [24, 25, 26]);
    }

    #[test]
    fn sampleset_comes_from_previous_car() {
        let ls = LevelScript::parse(
            "CAR LMCAR01 < x >\nSAMPLESET 0\nCAR LMCAR03\nSAMPLESET 1\nCAR LMCAR32\nSAMPLESET 4\nCAR LMCAR01\nSAMPLESET 7\n",
        );
        let m = sets_per_model(&ls);
        assert_eq!(m.get("LMCAR01"), Some(&0), "the 1st one counts");
        assert_eq!(m.get("LMCAR03"), Some(&1));
        assert_eq!(m.get("LMCAR32"), Some(&4));
        assert_eq!(m.len(), 3);
    }

    fn lim() -> RegimeThresholds {
        RegimeThresholds {
            l_a: 6000,
            l_b: 5000,
            l_c: 3000,
            l_d: 2000,
        }
    }
    const G: [i32; 3] = [8000, 10_000, 12_000];

    #[test]
    fn rpm_strips_choose_voices() {
        let l = lim();
        assert_eq!(voice_volumes(0, 0xfff, G, &l, true).volumes, [0; 3]);
        assert_eq!(voice_volumes(4000, 0xfff, G, &l, false).volumes, [0; 3]);
        assert_eq!(
            voice_volumes(1000, 0, G, &l, true).volumes,
            [8000, 0, 0]
        );
        assert_eq!(
            voice_volumes(4000, 0, G, &l, true).volumes,
            [0, 10_000, 0]
        );
        assert_eq!(
            voice_volumes(7000, 0x1000, G, &l, true).volumes,
            [0, 0, 12_000]
        );
        let m = voice_volumes(7000, 0, G, &l, true).volumes;
        assert_eq!(m[0], 0);
        assert_eq!(m[2], 0, "throttle 0: x = 0");
        assert!(m[1] > 0);
    }

    #[test]
    fn crossfade_is_continuous_and_from_equal_power() {
        let l = lim();
        let m = voice_volumes(5500, 0xfff, G, &l, true).volumes;
        assert!(m[1] > 0 && m[2] > 0, "{m:?}");
        let p = (m[1] as f64 / 10_000.0).powi(2) + (m[2] as f64 / 12_000.0).powi(2);
        assert!((p - 1.0).abs() < 0.02, "power {p}");
        let in_b = voice_volumes(5001, 0xfff, G, &l, true).volumes;
        assert!(in_b[1] >= 9_990 && in_b[2] < 100, "{in_b:?}");
        let mix = voice_volumes(2500, 0xfff, G, &l, true);
        assert!(mix.volumes[0] > 0 && mix.volumes[1] > 0 && mix.volumes[2] == 0);
        assert!(!mix.emit_voice2);
    }

    fn vol(rpm: i32, acel: i32) -> EngineMix {
        voice_volumes(rpm, acel, G, &RegimeThresholds::default(), true)
    }

    #[test]
    fn cross_l_d_1500() {
        assert_eq!(vol(1499, 0).volumes, [8000, 0, 0]);
        let m = vol(1500, 0);
        assert!(m.volumes[0] > 0 && m.volumes[1] == 0, "{m:?}"); // x = 0
        let m = vol(1501, 0);
        assert!(
            m.volumes[1] > 0 && m.volumes[0] > 0 && m.volumes[2] == 0,
            "{m:?}"
        );
        assert!(!m.emit_voice2);
    }

    #[test]
    fn cross_l_c_1800() {
        let m = vol(1799, 0);
        assert!(m.volumes[0] > 0 && m.volumes[1] > 0, "{m:?}");
        assert!(!m.emit_voice2);
        assert_eq!(vol(1801, 0).volumes, [0, 10_000, 0]);
        assert!(vol(1801, 0).emit_voice2);
    }

    #[test]
    fn cross_l_b_2000() {
        assert_eq!(vol(2000, 0xfff).volumes, [0, 10_000, 0]);
        let m = vol(2001, 0xfff).volumes;
        assert_eq!(m[0], 0);
        assert!(m[1] > 9_900 && m[2] > 0 && m[2] < 100, "{m:?}");
        let m = vol(4000, 0xfff).volumes;
        assert!(m[1] > 0 && m[2] > 0, "{m:?}");
    }

    #[test]
    fn cross_l_6000() {
        assert_eq!(vol(6001, 0x1000).volumes, [0, 0, 12_000]);
        let m = vol(6001, 0xfff).volumes;
        assert!(m[1] > 0 && m[2] < 12_000, "{m:?}");
        let m = vol(6000, 0xfff).volumes;
        assert!(m[1] > 0 && m[2] < 12_000, "{m:?}");
    }
}
