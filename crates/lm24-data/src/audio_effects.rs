//! The sound effects of `FUN_0047d270` (lemans.exe): given the state of the car, which effect
//! plays, at what volume and pitch. `lm24-engine::audio::Scene` plays them and `lm24-app::sound`
//! links them to the car.
//!
//! The volume and pitch constants were read from the running game (they live in uninitialised
//! data).

/// Sample id of the gear change click.
pub const ID_SWAP_CRACK: u32 = 0x2e;
/// Id of effect `0x2f` (the engine crackle).
pub const ID_EFFECT_2F: u32 = 0x2f;
/// Id of the impact/roughness `0x20`.
pub const ID_IMPACT: u32 = 0x20;
/// Id of hit `0x30` (`car+0x1e9c`).
pub const ID_IMPACT_30: u32 = 0x30;
/// Id of hit `0x31` (`car+0x1e9e`).
pub const ID_IMPACT_31: u32 = 0x31;

/// `DAT_004b1414`: volume of the gear change click.
pub const VOL_SWAP_CRACK: i32 = 0x4000;
/// `DAT_004b1418`: pitch of the gear change click.
pub const PITCH_SWAP_CRACK: i32 = 22050;
/// `DAT_004b1428`.
pub const VOL_EFFECT_2F: i32 = 0x4000;
/// `DAT_004b142c`.
pub const PITCH_EFFECT_2F: i32 = 22050;
/// `DAT_004b12fc`: 14000.
pub const VOL_IMPACT: i32 = 0x36b0;
/// `DAT_004b1300`.
pub const PITCH_IMPACT: i32 = 22050;
/// `DAT_004b143c`.
pub const VOL_IMPACT_30: i32 = 0x4000;
/// `DAT_004b1440`.
pub const PITCH_IMPACT_30: i32 = 22050;
/// `DAT_004b1450`.
pub const VOL_IMPACT_31: i32 = 0x4000;
/// `DAT_004b1454`.
pub const PITCH_IMPACT_31: i32 = 22050;

/// Id of the strong hit against the track, `0x1e` (`0x47bb60`).
pub const ID_STRONG_IMPACT: u32 = 0x1e;
/// Id of the medium hit against the track, `0x21` (`0x47bba0`).
pub const ID_MEAN_IMPACT: u32 = 0x21;
/// `DAT_004b12d4`: 16384.
pub const VOL_STRONG_IMPACT: i32 = 16384;
/// `DAT_004b12d8`: 22050.
pub const PITCH_STRONG_IMPACT: i32 = 22050;
/// `DAT_004b1310`: 12000.
pub const VOL_MEAN_IMPACT: i32 = 12000;
/// `DAT_004b1314`: 44100.
pub const PITCH_MEAN_IMPACT: i32 = 44100;
/// The material whose hit plays `0x20` (`0x47bb39`): record 5 of the material table (WOOD).
pub const IMPACT_MATERIAL: i32 = 5;

/// The sound of a hit against the track (`FUN_0047b980`, `0x47bb35..0x47bc08`), by material and
/// strength; the sparks are in `lm24_engine::sparks`.
pub fn impact_sound_with_track(
    impulse: i32,
    friction: i32,
    material: i32,
    sparks: bool,
    material_sound: i32,
) -> Option<Effect> {
    let f = impulse.wrapping_sub(0x83).max(0);
    if material == IMPACT_MATERIAL {
        if f <= 0x3e8 {
            return None;
        }
        return Some(Effect {
            id: ID_IMPACT,
            volume: f.wrapping_mul(VOL_IMPACT) >> 13,
            pitch: PITCH_IMPACT,
        });
    }
    if f > 0xbb8 {
        return Some(Effect {
            id: ID_STRONG_IMPACT,
            volume: (f.wrapping_mul(VOL_STRONG_IMPACT) >> 13) >> 2,
            pitch: PITCH_STRONG_IMPACT,
        });
    }
    if sparks || material_sound == 0x22 {
        return Some(Effect {
            id: ID_MEAN_IMPACT,
            volume: friction.wrapping_mul(VOL_MEAN_IMPACT) >> 10,
            pitch: PITCH_MEAN_IMPACT,
        });
    }
    None
}

/// The distance (`u`) from car `P` to the camera (`DAT_006fd418`) beyond which a touch between cars
/// makes no sound (`0x481ba2`).
pub const TOUCH_SOUND_RANGE: i32 = 0x6c66;
/// The radio message of a strong touch between cars (`ComPlay(0x94)`, `0x481c37`).
pub const STRONG_TOUCH_RADIO: u32 = 0x94;
/// The radio message of a medium touch between cars (`ComPlay(0x93)`, `0x481ca3`).
pub const MEAN_TOUCH_RADIO: u32 = 0x93;

/// The sound of a touch between cars (`0x481bad..0x481cc5`), already within the camera range, where
/// `dv` is the relative velocity.
pub fn touch_sound_between_cars(dv: [i32; 3]) -> (Option<Effect>, Option<u32>) {
    let a = |v: i32| (v ^ (v >> 31)).wrapping_sub(v >> 31);
    let s = a(dv[0]).wrapping_add(a(dv[1])).wrapping_add(a(dv[2])) >> 6;
    let (effect, radio) = if s > 0x32 {
        let volume = crate::car_sim::vec_length(dv[0], dv[1], dv[2]).wrapping_mul(2);
        (
            Effect {
                id: ID_STRONG_IMPACT,
                volume,
                pitch: PITCH_STRONG_IMPACT,
            },
            STRONG_TOUCH_RADIO,
        )
    } else if s > 0xa {
        let volume = crate::car_sim::vec_length(dv[0], dv[1], dv[2]).wrapping_mul(VOL_MEAN_IMPACT) >> 12;
        (
            Effect {
                id: ID_MEAN_IMPACT,
                volume,
                pitch: PITCH_MEAN_IMPACT,
            },
            MEAN_TOUCH_RADIO,
        )
    } else {
        return (None, None);
    };
    ((effect.volume != 0).then_some(effect), Some(radio))
}

/// `DAT_004a496c`.
pub const MAGIC_496C: u32 = 0x3E88_CB3D;
/// `DAT_004a4970`.
pub const MAGIC_4970: u32 = 0x0779_75B9;
/// `DAT_004a4974`.
pub const MAGIC_4974: u32 = 0x9F6E_4535;

/// A request `sound_PlaySample(handle, id, volume, pitch)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    /// Sample id.
    pub id: u32,
    /// Volume (`0x4000` = full).
    pub volume: i32,
    /// Pitch (Hz).
    pub pitch: i32,
}

/// The compiler's division by magic multiplication, with the sign correction `x >> 31`.
pub fn magic_division(x: i32, magic: u32, k: u32) -> i32 {
    let s = (x >> 31) as u32;
    let product = (u64::from(x as u32 ^ s)) * u64::from(magic);
    (((product >> k) as u32) ^ s) as i32
}

/// Gear change click `0x2e` (end of `0x47d270`): only for the player and with the flag `car+0x251d`
/// set, which it clears.
pub fn swap_crack(
    flag_251d: &mut bool,
    is_player: bool,
    car_26e5: bool,
) -> Option<Effect> {
    if !is_player || !*flag_251d {
        return None;
    }
    *flag_251d = false;
    let volume = if car_26e5 {
        VOL_SWAP_CRACK
    } else {
        VOL_SWAP_CRACK.wrapping_mul(0xaab) >> 12
    };
    Some(Effect {
        id: ID_SWAP_CRACK,
        volume,
        pitch: PITCH_SWAP_CRACK,
    })
}

/// What effect `0x2f` reads from the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Estado2f {
    /// `car+0x2090 > 0` (engine alive).
    pub live_engine: bool,
    /// `car+0x2528`.
    pub current_rpm: i32,
    /// `car+0x252c`.
    pub previous_rpm: i32,
    /// `car+0x2500` (brake).
    pub brake: i32,
    /// `car+0x20a0 != 0` (the limiter cut).
    pub cut: bool,
    /// `car+0x20a1 != 0`: always `false` (the original only writes 0 there).
    pub flag_20a1: bool,
    /// `car+0x262c` (longitudinal speed).
    pub speed: i32,
    /// `DAT_00706255 != 0` (pause).
    pub pause: bool,
    /// `car+0x21c0`: the cooldown; this module only writes it (12/6/6/2).
    pub cooldown: i32,
    /// `car+0x21bc`: the drawn variant (0..3).
    pub variant: i32,
}

impl Estado2f {
    /// The decrement of the cooldown `car+0x21c0` (`0x40580b`), only if `> 0`, once per drawn
    /// frame.
    pub fn drawing_frame(&mut self) {
        if self.cooldown > 0 {
            self.cooldown -= 1;
        }
    }
}

/// Effect `0x2f`, with the original's evaluation order and random draws.
pub fn effect_2f(e: &mut Estado2f, rand: &mut dyn FnMut(i32) -> i32) -> Option<Effect> {
    if !e.live_engine {
        return None;
    }
    let mut fire = false;
    if e.previous_rpm != e.current_rpm && e.current_rpm <= e.previous_rpm && e.brake == 0 {
        fire = rand(6) == 0;
    }
    if !fire {
        fire = e.cut || e.flag_20a1;
    }
    if !fire && -10 < e.speed && e.speed < 10 {
        fire = rand(60) < 10;
    }
    if !fire || e.pause || e.cooldown != 0 {
        return None;
    }
    let k = rand(4);
    e.variant = k;
    let d = VOL_EFFECT_2F;
    let volume = match k {
        0 => {
            e.cooldown = 12;
            d
        }
        1 => {
            e.cooldown = 6;
            d.wrapping_mul(0xc00) >> 12
        }
        2 => {
            e.cooldown = 6;
            d.wrapping_shl(11) >> 12
        }
        3 => {
            e.cooldown = 2;
            d.wrapping_shl(10) >> 12
        }
        _ => 0,
    };
    Some(Effect {
        id: ID_EFFECT_2F,
        volume,
        pitch: PITCH_EFFECT_2F,
    })
}

/// Volume of impact `0x20` (`car+0x25e7 != 0`), from the vertical speed `sum = car+0x78 +
/// car+0x34`.
pub fn impact_0x20(vertical_sum: i32) -> Effect {
    let s = vertical_sum >> 31;
    let abs = (vertical_sum ^ s).wrapping_sub(s);
    let mut volume = if abs < 0xd49 {
        0
    } else {
        VOL_IMPACT.wrapping_mul(abs) >> 13
    };
    if vertical_sum < -0x83 {
        volume = VOL_IMPACT;
        if -0x8301 < vertical_sum {
            let n = vertical_sum.wrapping_neg().wrapping_mul(VOL_IMPACT);
            volume = magic_division(n, MAGIC_496C, 46).wrapping_add(VOL_IMPACT >> 3);
        }
    }
    Effect {
        id: ID_IMPACT,
        volume,
        pitch: PITCH_IMPACT,
    }
}

/// Hit `0x31` if `car+0x1e9e != 0`.
pub fn impact_31(car_1e9e: bool) -> Option<Effect> {
    car_1e9e.then_some(Effect {
        id: ID_IMPACT_31,
        volume: VOL_IMPACT_31,
        pitch: PITCH_IMPACT_31,
    })
}

/// Hit `0x30` if `car+0x1e9c != 0`.
pub fn impact_30(car_1e9c: bool) -> Option<Effect> {
    car_1e9c.then_some(Effect {
        id: ID_IMPACT_30,
        volume: VOL_IMPACT_30,
        pitch: PITCH_IMPACT_30,
    })
}

/// Samples `0x2f` and `0x20` always restart their buffer in `sound.dll` (`0x10002f0e–f1c`); the
/// others reuse it.
pub fn restart_buffer(id: u32) -> bool {
    id == ID_EFFECT_2F || id == ID_IMPACT
}

//
// Rolling/skidding (0x1f/0x22), by material
//

/// How many material records there are (`DAT_004bcfc8 + kind*0x60`, `kind` in `0..=11`).
pub const MATERIALS_WITH_SOUND: usize = 12;
/// Threshold of the roughness accumulator (`car+0x266c`).
pub const ROUGHNESS_THRESHOLD: i32 = 0x2e40;
/// Maximum rise of the smoothed volume per call (`car+0x2594`).
pub const VOLUME_CLIMB: i32 = 0x800;

/// The 3 fields `0x47d270` reads from `T[id]` (`4b107c + id*0x14`): `A=[4b107c]`, `B=[4b1080]`,
/// `C=[4b1084]`. The table is filled at run time from the sample table of the `.trk`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SoundInput {
    /// `[4b107c + id*0x14]` (the gain).
    pub a: i32,
    /// `[4b1080 + id*0x14]` (the slope).
    pub b: i32,
    /// `[4b1084 + id*0x14]` (a base).
    pub c: i32,
}

/// The sound table by id, from the sample table of the `.trk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundsTable {
    inputs: Vec<SoundInput>,
}

impl SoundsTable {
    /// The sound table from the sample table of the `.trk`.
    pub fn from_sample_table(t: &crate::engine_audio::SampleTable) -> Self {
        SoundsTable {
            inputs: t
                .records
                .iter()
                .map(|r| SoundInput {
                    a: r.gain,
                    b: r.slope,
                    c: r.base,
                })
                .collect(),
        }
    }

    /// A table already built (tests).
    pub fn from_inputs(inputs: Vec<SoundInput>) -> Self {
        SoundsTable { inputs }
    }

    /// The record of `id`, if it exists.
    pub fn input(&self, id: i32) -> Option<SoundInput> {
        usize::try_from(id)
            .ok()
            .and_then(|i| self.inputs.get(i).copied())
    }
}

/// Default sound id of each material: the original clears the 12 records of `0x60` B (`0x4bcf6c`,
/// field `+0x5c`) and then sets some defaults.
pub const DEFAULT_MATERIAL_SOUND: [i32; MATERIALS_WITH_SOUND] =
    [0, 0x22, 0x1f, 0, 0, 0x20, 0, 0, 0, 0x22, 0, 0x22];

/// The sound id of each material (`DAT_004bcfc8 + kind*0x60`): the defaults
/// ([`DEFAULT_MATERIAL_SOUND`]) changed by the `MATERIALSOUND` lines of the `.ls`.
pub fn material_sound(ls: &crate::ls::LevelScript) -> [i32; MATERIALS_WITH_SOUND] {
    let mut r = DEFAULT_MATERIAL_SOUND;
    for c in ls.with("MATERIALSOUND") {
        let Some(kind) = c.arg(0).and_then(crate::ls_actions::material_kind) else {
            continue;
        };
        let Some(v) = c.arg_i64(1) else {
            continue;
        };
        if let Some(slot) = r.get_mut(kind as usize) {
            *slot = v as i32;
        }
    }
    r
}

/// What `0x47d270` reads from the car for rolling/skidding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceInput {
    /// `car+0x511 != 0`.
    pub active: bool,
    /// `car+0x2624..27`: material index of each wheel (`-1` = none).
    pub indices: [i32; 4],
    /// The sound id of each material ([`material_sound`]).
    pub material_sound: [i32; MATERIALS_WITH_SOUND],
    /// `car+0x2574..80`: the forces per wheel.
    pub forces: [i32; 4],
    /// `car+0x262c`: longitudinal speed.
    pub speed: i32,
}

/// The per-car state `0x47d270` keeps for this branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SurfaceState {
    /// `car+0x2594`: the smoothed volume.
    pub soft_volume: i32,
    /// `car+0x266c`: the roughness accumulator.
    pub accumulator: i32,
}

/// What the branch asks of `sound_PlaySample(car+0x14, ..)`, in the original's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SurfaceOutput {
    /// The roughness `0x20` (played before the rolling).
    pub roughness: Option<Effect>,
    /// Rolling/skidding/generic (`PlaySample(kind, vol, pitch)` at the end).
    pub scroll: Option<Effect>,
}

/// `|x|` through the original's `(x ^ s) - s`.
fn abs_ghidra(x: i32) -> i32 {
    let s = x >> 31;
    (x ^ s).wrapping_sub(s)
}

/// The chosen material index: the first wheel whose sound is `0x20`; otherwise the first with index
/// `!= -1`; `None` if all are `-1`.
pub fn chosen_material(
    indices: [i32; 4],
    material_sound: &[i32; MATERIALS_WITH_SOUND],
) -> Option<i32> {
    let sound = |i: i32| {
        usize::try_from(i)
            .ok()
            .and_then(|u| material_sound.get(u))
            .copied()
    };
    indices
        .iter()
        .copied()
        .find(|&i| i != -1 && sound(i) == Some(0x20))
        .or_else(|| indices.iter().copied().find(|&i| i != -1))
}

/// Rolling/skidding (`0x1f`/`0x22`), generic by material, and roughness `0x20` (part of
/// `FUN_0047d270`).
pub fn surface(
    est: &mut SurfaceState,
    e: &SurfaceInput,
    table: &SoundsTable,
) -> SurfaceOutput {
    let mut output = SurfaceOutput::default();
    if !e.active {
        est.soft_volume = 0;
        return output;
    }
    let mut vol: i32 = 0;
    let mut pitch: i32 = 0;
    let mut kind: i32 = 0;
    if let Some(idx) = chosen_material(e.indices, &e.material_sound) {
        kind = usize::try_from(idx)
            .ok()
            .and_then(|u| e.material_sound.get(u))
            .copied()
            .unwrap_or(0);
        let sum = e
            .forces
            .iter()
            .fold(0i32, |a, &f| a.wrapping_add(abs_ghidra(f)))
            .min(0x7fff);
        let v = e.speed;
        let u6 = (sum.wrapping_mul(v) >> 15).min(0x2000);
        let av = abs_ghidra(v);
        if kind == 0 {
            vol = 0;
        } else if let Some(t) = table.input(kind) {
            if kind == 0x1f || kind == 0x22 {
                if u6 >= 0x49 {
                    if u6 < 0x1121 {
                        let p = t.a.wrapping_mul(u6);
                        vol = t.a.wrapping_add(magic_division(p, MAGIC_4970, 39)) >> 1;
                        let q = u6.wrapping_mul(t.b);
                        pitch = magic_division(q, MAGIC_4970, 41).wrapping_add(t.c);
                    } else {
                        vol = t.a;
                        pitch = t.c.wrapping_add(t.b >> 2);
                    }
                }
            } else if kind == 0x20 {
                let t20 = t;
                let mut base = t20.a >> 2;
                if av < 0x3362 {
                    base = magic_division(base.wrapping_mul(av), MAGIC_4974, 45);
                }
                let three = t20.a.wrapping_mul(3);
                est.accumulator = est.accumulator.wrapping_add(av);
                let mut play_pitch = 0;
                if est.accumulator >= ROUGHNESS_THRESHOLD {
                    play_pitch = t20.b.wrapping_add(av >> 14);
                    loop {
                        est.accumulator = est.accumulator.wrapping_sub(ROUGHNESS_THRESHOLD);
                        if est.accumulator < ROUGHNESS_THRESHOLD {
                            break;
                        }
                    }
                }
                if play_pitch != 0 {
                    output.roughness = Some(Effect {
                        id: ID_IMPACT,
                        volume: base.wrapping_add(three >> 2),
                        pitch: play_pitch,
                    });
                }
                vol = 0;
            } else if av.wrapping_add(abs_ghidra(u6).wrapping_mul(4)) >= 0x88f {
                let mut b = t.b;
                let a = t.a;
                let mut v7 = a;
                if av < 0x3362 {
                    b = magic_division(b.wrapping_mul(av), MAGIC_4974, 45);
                    v7 = magic_division(av.wrapping_mul(a), MAGIC_4974, 45);
                }
                if u6 != 0 {
                    let added = if u6 < 0x1121 {
                        magic_division(a.wrapping_mul(u6).wrapping_mul(4), MAGIC_4970, 39)
                    } else {
                        a.wrapping_mul(4)
                    };
                    v7 = v7.wrapping_add(added);
                    if u6 < 0x1121 {
                        b = b.wrapping_add(magic_division(u6.wrapping_mul(b), MAGIC_4970, 39));
                    } else {
                        b = b.wrapping_mul(2);
                    }
                }
                vol = v7;
                pitch = b.wrapping_add(t.c);
            }
        }
    }
    let new = est.soft_volume.wrapping_add(VOLUME_CLIMB).min(vol);
    est.soft_volume = new;
    if new != 0 && kind != 0x20 {
        output.scroll = Some(Effect {
            id: kind as u32,
            volume: new,
            pitch,
        });
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripted(
        values: Vec<i32>,
    ) -> (
        impl FnMut(i32) -> i32,
        std::rc::Rc<std::cell::RefCell<Vec<i32>>>,
    ) {
        let requests = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let p = requests.clone();
        let mut i = 0;
        (
            move |n| {
                p.borrow_mut().push(n);
                let v = values.get(i).copied().unwrap_or(1);
                i += 1;
                v
            },
            requests,
        )
    }

    #[test]
    fn measure_constants() {
        assert_eq!(VOL_IMPACT, 14000);
        assert_eq!(MAGIC_496C, 0x3E88CB3D);
        assert_eq!(MAGIC_4970, 0x077975B9);
        assert_eq!(MAGIC_4974, 0x9F6E4535);
        assert_eq!(PITCH_SWAP_CRACK, 22050);
    }

    #[test]
    fn magic_division_and_decompiled_count_and_matches_with_real_division() {
        for &(m, k) in &[
            (MAGIC_496C, 46),
            (MAGIC_4970, 39),
            (MAGIC_4970, 41),
            (MAGIC_4974, 45),
        ] {
            let divider = (1u64 << k) as f64 / f64::from(m);
            for &x in &[0i32, 1, 4096, 5000, 100_000, 1_000_000, 70_000_000] {
                let expected = ((u128::from(x as u32) * u128::from(m)) >> k) as i32;
                assert_eq!(magic_division(x, m, k), expected, "x={x} M={m:#x} k={k}");
                let real = (f64::from(x) / divider).floor() as i32;
                assert!((magic_division(x, m, k) - real).abs() <= 1, "x={x}");
                if x > 0 {
                    let neg = magic_division(-x, m, k);
                    let pos = ((u128::from((x - 1) as u32) * u128::from(m)) >> k) as i32;
                    assert_eq!(neg, !pos, "x=-{x}");
                }
            }
        }
    }

    #[test]
    fn crack_only_player_clears_flag_and_volume_depends_from_26e5() {
        let mut f = true;
        assert_eq!(swap_crack(&mut f, false, true), None);
        assert!(f, "a car that is not the player's does not clear the flag");
        let e = swap_crack(&mut f, true, true).unwrap();
        assert_eq!((e.id, e.volume, e.pitch), (0x2e, 0x4000, 22050));
        assert!(!f, "clears the flag");
        assert_eq!(swap_crack(&mut f, true, true), None, "only once");
        let mut f = true;
        let e = swap_crack(&mut f, true, false).unwrap();
        assert_eq!(e.volume, 0x4000 * 0xaab >> 12);
        assert_eq!(e.volume, 10924);
    }

    fn stopped() -> Estado2f {
        Estado2f {
            live_engine: true,
            current_rpm: 800,
            previous_rpm: 800,
            ..Default::default()
        }
    }

    #[test]
    fn effect_2f_volumes_is_four_variant_cooldowns() {
        for (k, vol, cd) in [(0, 16384, 12), (1, 12288, 6), (2, 8192, 6), (3, 4096, 2)] {
            let mut e = stopped();
            let (mut r, _) = scripted(vec![5, k]);
            let f = effect_2f(&mut e, &mut r).expect("triggers");
            assert_eq!((f.id, f.volume, f.pitch), (0x2f, vol, 22050), "k={k}");
            assert_eq!((e.cooldown, e.variant), (cd, k));
        }
    }

    #[test]
    fn draw_effect_2f_order_is_short_circuit() {
        let (mut r, p) = scripted(vec![30]);
        assert_eq!(effect_2f(&mut stopped(), &mut r), None);
        assert_eq!(*p.borrow(), vec![60]);
        let mut e = stopped();
        e.previous_rpm = 900;
        let (mut r, p) = scripted(vec![3, 30]);
        assert_eq!(effect_2f(&mut e, &mut r), None);
        assert_eq!(*p.borrow(), vec![6, 60]);
        e.brake = 1;
        let (mut r, p) = scripted(vec![30]);
        effect_2f(&mut e, &mut r);
        assert_eq!(*p.borrow(), vec![60]);
        let mut e = stopped();
        e.speed = 5000;
        e.cut = true;
        let (mut r, p) = scripted(vec![2]);
        assert!(effect_2f(&mut e, &mut r).is_some());
        assert_eq!(*p.borrow(), vec![4]);
        let mut e = stopped();
        e.cooldown = 3;
        let (mut r, p) = scripted(vec![5, 0]);
        assert_eq!(effect_2f(&mut e, &mut r), None);
        assert_eq!(*p.borrow(), vec![60]);
        assert_eq!(e.cooldown, 3, "the cooldown is not decremented here");
        let mut e = stopped();
        e.pause = true;
        let (mut r, _) = scripted(vec![5, 0]);
        assert_eq!(effect_2f(&mut e, &mut r), None);
        let mut e = stopped();
        e.live_engine = false;
        let (mut r, p) = scripted(vec![5, 0]);
        assert_eq!(effect_2f(&mut e, &mut r), None);
        assert!(p.borrow().is_empty());
    }

    #[test]
    fn effect_2f_in_fast_motion_does_not_fire_by_branch_60() {
        let mut e = stopped();
        e.speed = 10;
        let (mut r, p) = scripted(vec![0]);
        assert_eq!(effect_2f(&mut e, &mut r), None);
        assert!(p.borrow().is_empty());
        e.speed = -10;
        assert_eq!(effect_2f(&mut e, &mut r), None);
        e.speed = -9;
        let (mut r, _) = scripted(vec![0, 0]);
        assert!(effect_2f(&mut e, &mut r).is_some());
    }

    #[test]
    fn touch_sound_between_cars_by_relative_speed() {
        let len = |v: [i32; 3]| crate::car_sim::vec_length(v[0], v[1], v[2]);
        let dv = [51 << 6, 0, 0];
        let (e, r) = touch_sound_between_cars(dv);
        let e = e.unwrap();
        assert_eq!((e.id, e.volume, e.pitch, r), (0x1e, 2 * len(dv), 22050, Some(0x94)));
        let dv = [-(20 << 6), 20 << 6, 10 << 6];
        let (e, r) = touch_sound_between_cars(dv);
        let e = e.unwrap();
        assert_eq!((e.id, e.volume, e.pitch, r), (0x21, len(dv) * 12000 >> 12, 44100, Some(0x93)));
        assert_eq!(touch_sound_between_cars([10 << 6, 0, 0]), (None, None));
    }

    #[test]
    fn impact_sound_with_track_by_three_branches() {
        let s = impact_sound_with_track;
        assert_eq!(s(0x83 + 1000, 0, 5, false, 0), None);
        let e = s(0x83 + 2000, 0, 5, false, 0).unwrap();
        assert_eq!((e.id, e.volume, e.pitch), (0x20, 2000 * 14000 >> 13, 22050));
        let e = s(0x83 + 3001, 77, 0, false, 0).unwrap();
        assert_eq!((e.id, e.volume, e.pitch), (0x1e, (3001 * 16384 >> 13) >> 2, 22050));
        let e = s(0x83 + 3000, 300, 0, true, 0).unwrap();
        assert_eq!((e.id, e.volume, e.pitch), (0x21, 300 * 12000 >> 10, 44100));
        assert_eq!(s(500, 300, 1, false, 0x22).unwrap().id, 0x21);
        assert_eq!(s(500, 300, 2, false, 0x1f), None);
        assert_eq!(s(10, 0, 5, false, 0), None);
    }

    #[test]
    fn impact_0x20_by_decompiled() {
        assert_eq!(impact_0x20(100).volume, 0);
        assert_eq!(impact_0x20(0xd48).volume, 0);
        assert_eq!(impact_0x20(0x3000).volume, 21000);
        assert_eq!(impact_0x20(-100).volume, 0);
        assert_eq!(impact_0x20(-0x83).volume, 0);
        assert_eq!(impact_0x20(-1000).volume, 208 + 1750);
        assert_eq!(
            impact_0x20(-1000).volume,
            magic_division(14_000_000, MAGIC_496C, 46) + 1750
        );
        assert_eq!(impact_0x20(-0x8301).volume, 14000);
        assert_eq!(impact_0x20(-0x9000).volume, 14000);
        assert_eq!(impact_0x20(-0x9000).pitch, 22050);
    }

    #[test]
    fn impacts_play_only_with_flag() {
        assert_eq!(impact_31(false), None);
        assert_eq!(impact_30(false), None);
        let a = impact_31(true).unwrap();
        let b = impact_30(true).unwrap();
        assert_eq!((a.id, a.volume, a.pitch), (0x31, 0x4000, 22050));
        assert_eq!((b.id, b.volume, b.pitch), (0x30, 0x4000, 22050));
    }

    #[test]
    fn only_2f_and_20_restart() {
        assert!(restart_buffer(0x2f) && restart_buffer(0x20));
        assert!(!restart_buffer(0x2e) && !restart_buffer(0x30) && !restart_buffer(0x31));
    }


    fn div_real(x: i64, m: u32, k: u32) -> f64 {
        x as f64 * f64::from(m) / (1u64 << k) as f64
    }

    fn table() -> SoundsTable {
        let mut v = vec![SoundInput::default(); 0x38];
        v[0x1f] = SoundInput {
            a: 0x36b0,
            b: 0x5622,
            c: 0x5622,
        };
        v[0x20] = SoundInput {
            a: 0x36b0,
            b: 0x5622,
            c: 0x5622,
        };
        v[0x21] = SoundInput {
            a: 0x2ee0,
            b: 0xac44,
            c: 0x5622,
        };
        v[0x22] = SoundInput {
            a: 0x36b0,
            b: 0x5622,
            c: 0x5622,
        };
        SoundsTable::from_inputs(v)
    }

    fn sounds() -> [i32; MATERIALS_WITH_SOUND] {
        let mut s = [0; MATERIALS_WITH_SOUND];
        s[1] = 0x20;
        s[2] = 0x22;
        s[3] = 0x21;
        s[4] = 0x1f;
        s
    }

    fn input(indices: [i32; 4], forces: [i32; 4], v: i32) -> SurfaceInput {
        SurfaceInput {
            active: true,
            indices,
            material_sound: sounds(),
            forces,
            speed: v,
        }
    }

    #[test]
    fn inactive_car_zeros_soft_volume_and_does_not_play() {
        let mut est = SurfaceState {
            soft_volume: 5000,
            accumulator: 77,
        };
        let mut e = input([2; 4], [0x2000, 0, 0, 0], 0x8000);
        e.active = false;
        let s = surface(&mut est, &e, &table());
        assert_eq!(s, SurfaceOutput::default());
        assert_eq!(est.soft_volume, 0);
        assert_eq!(est.accumulator, 77, "the accumulator is not touched");
    }

    #[test]
    fn material_choice() {
        let s = sounds();
        assert_eq!(chosen_material([2, -1, 1, 3], &s), Some(1));
        assert_eq!(chosen_material([-1, -1, -1, 1], &s), Some(1));
        assert_eq!(chosen_material([-1, 3, 2, 4], &s), Some(3));
        assert_eq!(chosen_material([-1, -1, -1, 4], &s), Some(4));
        assert_eq!(chosen_material([-1; 4], &s), None);
    }

    #[test]
    fn all_wheels_without_material_zero_soft_volume() {
        let mut est = SurfaceState {
            soft_volume: 9000,
            accumulator: 0,
        };
        let s = surface(&mut est, &input([-1; 4], [0x2000; 4], 0x8000), &table());
        assert_eq!(s, SurfaceOutput::default());
        assert_eq!(est.soft_volume, 0);
    }

    #[test]
    fn material_without_sound_is_silence() {
        let mut est = SurfaceState::default();
        let s = surface(&mut est, &input([0; 4], [0x2000; 4], 0x8000), &table());
        assert_eq!(s, SurfaceOutput::default());
    }

    #[test]
    fn scroll_0x22_threshold_0x49_and_interpolation_until_0x1121() {
        let t = table();
        let play = |u6: i32, soft: i32| {
            let mut est = SurfaceState {
                soft_volume: soft,
                accumulator: 0,
            };
            let s = surface(&mut est, &input([2; 4], [u6, 0, 0, 0], 0x8000), &t);
            (s, est)
        };
        assert_eq!(play(0x48, 0x7000).0, SurfaceOutput::default());
        let (s, est) = play(0x49, 0x7000);
        let e = s.scroll.expect("0x49 plays");
        assert_eq!(e.id, 0x22);
        let a = 0x36b0i64;
        let expected = (a + (div_real(a * 0x49, MAGIC_4970, 39)).floor() as i64) >> 1;
        assert!(
            (i64::from(e.volume) - expected).abs() <= 1,
            "{} vs {expected}",
            e.volume
        );
        let p = (div_real(0x49 * 0x5622, MAGIC_4970, 41)).floor() as i64 + 0x5622;
        assert!((i64::from(e.pitch) - p).abs() <= 1, "{} vs {p}", e.pitch);
        assert_eq!(est.soft_volume, e.volume);
        let (s, _) = play(0x1121, 0x7000);
        let e = s.scroll.unwrap();
        assert_eq!((e.volume, e.pitch), (0x36b0, 0x5622 + (0x5622 >> 2)));
        let (s, _) = play(0x1120, 0x7000);
        let e = s.scroll.unwrap();
        assert!((e.volume - 0x36b0).abs() <= 8, "{}", e.volume);
        assert!(
            (e.pitch - (0x5622 + (0x5622 >> 2))).abs() <= 64,
            "{}",
            e.pitch
        );
    }

    #[test]
    fn scroll_0x1f_uses_same_count_with_record_0x1f() {
        let mut est = SurfaceState {
            soft_volume: 0x7000,
            accumulator: 0,
        };
        let s = surface(
            &mut est,
            &input([4; 4], [0x1121, 0, 0, 0], 0x8000),
            &table(),
        );
        let e = s.scroll.unwrap();
        assert_eq!((e.id, e.volume), (0x1f, 0x36b0));
    }

    #[test]
    fn volume_goes_up_in_maximum_0x800_per_call_and_goes_down_of_one_time() {
        let t = table();
        let ent = input([2; 4], [0x1121, 0, 0, 0], 0x8000);
        let mut est = SurfaceState::default();
        let v1 = surface(&mut est, &ent, &t).scroll.unwrap().volume;
        let v2 = surface(&mut est, &ent, &t).scroll.unwrap().volume;
        let v3 = surface(&mut est, &ent, &t).scroll.unwrap().volume;
        assert_eq!((v1, v2, v3), (0x800, 0x1000, 0x1800));
        let s = surface(&mut est, &input([2; 4], [0; 4], 0), &t);
        assert_eq!(s.scroll, None);
        assert_eq!(est.soft_volume, 0);
    }

    #[test]
    fn force_sum_uses_module_and_limits_0x7fff_and_u6_0x2000() {
        let t = table();
        // |−0x6000| + 0x6000 = 0xc000 → 0x7fff; v = 0x8000 → u6 = 0x7fff → 0x2000 (≥ 0x1121).
        let mut est = SurfaceState {
            soft_volume: 0x7000,
            accumulator: 0,
        };
        let e = surface(
            &mut est,
            &input([2; 4], [-0x6000, 0x6000, 0, 0], 0x8000),
            &t,
        )
        .scroll
        .unwrap();
        assert_eq!((e.volume, e.pitch), (0x36b0, 0x5622 + (0x5622 >> 2)));
    }

    #[test]
    fn roughness_0x20_accumulates_and_plays_to_pass_0x2e40() {
        let t = table();
        let mut est = SurfaceState::default();
        let ent = input([1; 4], [0x2000; 4], 0x2000);
        let s = surface(&mut est, &ent, &t);
        assert_eq!((s.roughness, s.scroll), (None, None));
        assert_eq!(est.accumulator, 0x2000);
        let s = surface(&mut est, &ent, &t);
        let e = s.roughness.expect("plays");
        assert_eq!((e.id, e.pitch), (0x20, 22050));
        let base = (div_real(i64::from(0x36b0 >> 2) * 0x2000, MAGIC_4974, 45)).floor() as i64;
        let expected = base + ((0x36b0 * 3) >> 2);
        assert!(
            (i64::from(e.volume) - expected).abs() <= 1,
            "{} vs {expected}",
            e.volume
        );
        assert_eq!(est.accumulator, 0x4000 - 0x2e40);
        assert_eq!(s.scroll, None, "the final volume of the branch is 0");
        assert_eq!(est.soft_volume, 0);
    }

    #[test]
    fn roughness_0x20_subtracts_in_cycle_and_above_0x3362_volume_not_scale() {
        let t = table();
        let mut est = SurfaceState {
            soft_volume: 0,
            accumulator: 0x10000,
        };
        let s = surface(&mut est, &input([1; 4], [0; 4], -0x4000), &t);
        let e = s.roughness.unwrap();
        assert_eq!(e.pitch, 22051);
        assert_eq!(e.volume, (0x36b0 >> 2) + ((0x36b0 * 3) >> 2));
        assert_eq!(est.accumulator, 0x14000 % 0x2e40);
    }

    #[test]
    fn roughness_0x20_in_exact_accumulator_threshold() {
        let t = table();
        let mut est = SurfaceState {
            soft_volume: 0,
            accumulator: 0x2e40 - 0x100,
        };
        let s = surface(&mut est, &input([1; 4], [0; 4], 0xff), &t);
        assert_eq!(s.roughness, None);
        let s = surface(&mut est, &input([1; 4], [0; 4], 1), &t);
        assert!(s.roughness.is_some());
        assert_eq!(est.accumulator, 0);
    }

    #[test]
    fn generic_threshold_0x88f_with_null_forces() {
        let t = table();
        let run = |v: i32| {
            let mut est = SurfaceState {
                soft_volume: 0x7000,
                accumulator: 0,
            };
            surface(&mut est, &input([3; 4], [0; 4], v), &t)
        };
        assert_eq!(run(0x88e).scroll, None);
        let e = run(0x88f).scroll.expect("plays at 0x88f");
        assert_eq!(e.id, 0x21);
        let vol = div_real(0x2ee0 * 0x88f, MAGIC_4974, 45).floor() as i64;
        let pit = div_real(0xac44 * 0x88f, MAGIC_4974, 45).floor() as i64 + 0x5622;
        assert!(
            (i64::from(e.volume) - vol).abs() <= 1,
            "{} vs {vol}",
            e.volume
        );
        assert!(
            (i64::from(e.pitch) - pit).abs() <= 1,
            "{} vs {pit}",
            e.pitch
        );
        let e = run(0x3362).scroll.unwrap();
        assert_eq!((e.volume, e.pitch), (0x2ee0, 0xac44 + 0x5622));
    }

    #[test]
    fn generic_with_forces_sum_two_terms() {
        let t = table();
        let mut est = SurfaceState {
            soft_volume: 0x7fff_0000u32 as i32 >> 1,
            accumulator: 0,
        };
        est.soft_volume = 0x10000;
        let v = 0x8000;
        let e = surface(&mut est, &input([3; 4], [0x1121, 0, 0, 0], v), &t)
            .scroll
            .unwrap();
        assert_eq!(e.volume, 0x2ee0 * 5);
        assert_eq!(e.pitch, 0xac44 * 2 + 0x5622);
        let mut est = SurfaceState {
            soft_volume: 0x10000,
            accumulator: 0,
        };
        let e = surface(&mut est, &input([3; 4], [0x100, 0, 0, 0], v), &t)
            .scroll
            .unwrap();
        let added = div_real(0x2ee0 * 0x100 * 4, MAGIC_4970, 39).floor() as i64;
        assert!(
            (i64::from(e.volume) - (0x2ee0 + added)).abs() <= 1,
            "{}",
            e.volume
        );
        let extra = div_real(0x100 * 0xac44, MAGIC_4970, 39).floor() as i64;
        assert!(
            (i64::from(e.pitch) - (0xac44 + extra + 0x5622)).abs() <= 1,
            "{}",
            e.pitch
        );
    }

    #[test]
    fn id_outside_table_is_silence() {
        let mut s = sounds();
        s[5] = 0x7f;
        let mut e = input([5; 4], [0x2000; 4], 0x8000);
        e.material_sound = s;
        let mut est = SurfaceState::default();
        assert_eq!(
            surface(&mut est, &e, &table()),
            SurfaceOutput::default()
        );
    }

    #[test]
    fn ls_materialsound() {
        let ls = crate::ls::LevelScript::from_obfuscated(&[]);
        assert_eq!(material_sound(&ls), DEFAULT_MATERIAL_SOUND);
        assert_eq!(
            material_sound(&ls),
            [0, 0x22, 0x1f, 0, 0, 0x20, 0, 0, 0, 0x22, 0, 0x22]
        );
        let ls = crate::ls::LevelScript::parse(
            "MATERIALSOUND TARMAC 34\nMATERIALSOUND GRAVEL 32\nMATERIALSOUND FOO 5\nMATERIALSOUND SAND x\n",
        );
        let m = material_sound(&ls);
        assert_eq!(m[2], 34); // TARMAC = 2
        assert_eq!(m[8], 32); // GRAVEL = 8
        assert_eq!(m[1], 0x22);
        assert_eq!(m[5], 0x20);
        assert_eq!(m[3], 0);
        assert_eq!(m.iter().filter(|&&x| x != 0).count(), 6);
    }
}
