//! The race drawing: the 3 object passes of `RaceRender`, the model routines, the particle effects
//! (dust/smoke/spray) and the rain (`DrawAmbientLayer`), read from `lemans.exe`.

//
// 1. The 3 passes of the race drawing
//

/// The three passes of the object drawing, in the order `RaceRender` (`0x4584a0`) does them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// 1st pass, the normal one. Always runs. Starts at `g_dwGfxStartPolyCount` (`0x458adf`).
    Opaque,
    /// 2nd pass, the transparency by object. Needs all three (`0x458eea`–`0x458ef8`): `DAT_006fd856
    /// == 0` (no fog), the alpha step on and polygons drawn in the 1st pass.
    ObjectAlpha,
    /// 3rd pass, the accumulated alphas. Needs `DAT_006c9f54 == 0` (not paused, `0x458fea`).
    AccumulatedAlpha,
}

/// The state the three passes depend on (the globals of `RaceRender`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassState {
    /// `DAT_006fd856`: there is fog (the `F` column of the weather condition). Switches the 2nd
    /// pass off.
    pub fog: bool,
    /// `DAT_006eadd8`: the alpha step is on (set to `1` at `0x450993`).
    pub alpha_on_step: bool,
    /// `DAT_006fd79c`: how many polygons the 1st pass drew (the 2nd pass does not run if it is 0).
    pub pass_1_polygons: i32,
    /// `DAT_006c9f54`: paused (the 3rd pass does not run).
    pub pause: bool,
}

impl Default for PassState {
    /// The state of a normal race: no fog, alpha step on, polygons, not paused.
    fn default() -> Self {
        Self {
            fog: false,
            alpha_on_step: true,
            pass_1_polygons: 1,
            pause: false,
        }
    }
}

impl PassState {
    /// Does this pass run in this frame? (see [`Pass`]).
    pub fn run(&self, pass: Pass) -> bool {
        match pass {
            Pass::Opaque => true,
            Pass::ObjectAlpha => {
                !self.fog && self.alpha_on_step && self.pass_1_polygons > 0
            }
            Pass::AccumulatedAlpha => !self.pause,
        }
    }
}

//
// 2. The model routines and the group rule
//

/// Which of the three routines draws the model, chosen by `model+0xd4` (`RaceRender`
/// `0x458e91`–`0x458e9d`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routine {
    /// `0x449a70` `DrawModelMeshDirect` (1st pass): submits without clipping
    /// (`g_dwGfxDrawPrimT`/`g_dwGfxDrawPrim`).
    Direct,
    /// `0x44cbd0` `DrawModelMeshClip` (1st pass): the same with clipping
    /// (`g_dwGfxDrawClipPrimT`/`g_dwGfxDrawClipPrim`), decided per group.
    Clip,
    /// `0x44c200` `DrawModelMeshLayered` (1st pass): the same, but the clipping test is bit `0x10`
    /// of `group+0x0e`.
    Layered,
}

/// The routine with which the model is drawn, from `model+0xd4` (see [`Routine`]).
pub fn model_routine(material_d4: u32) -> Routine {
    if material_d4 == 0 {
        Routine::Direct
    } else if material_d4 & 0x10 == 0 {
        Routine::Clip
    } else {
        Routine::Layered
    }
}

//
// 3. The particle effects
//

/// How many effect entries each car has (a fixed, reused list of 128).
pub const EFFECTS_PER_CAR: usize = 128;

/// Fields of an effect entry (`car + 0x680 + i*0x30`), from the 4 `Spawn*` and the advance
/// `FUN_0040d190`.
pub mod effect {
}

/// Type `997`: the rain spray (`SpawnWheelSpray`, `0x42aec0`; the id is written at `0x42af54`).
pub const SPRAY_KIND: i32 = 0x3e5;
/// Type `998`: the 2nd smoke (`SpawnWheelSmoke2`, `0x42ad80`), with a fixed dark colour
/// `(0x40,0x40,0x40)`.
pub const SMOKE_KIND_2: i32 = 0x3e6;
/// Type `999`: the normal smoke (`SpawnWheelSmoke`, `0x42ac40`), with the colour ramp (32 entries)
/// of `FUN_0040d190`.
pub const SMOKE_KIND: i32 = 0x3e7;

/// The test that thins the spray in `SpawnWheelSpray`: `frame % (class + 1) == 0`, with the drawing
/// frame counter `DAT_006fd860`.
pub fn spray_interval(rain_class: u8, frame: u32) -> bool {
    frame % (rain_class as u32 + 1) == 0
}

/// The intensity class `DAT_006eae14` from the rain density (thresholds in `FUN_0048f5c0`).
pub fn intensity_class(rain_density: u32) -> u8 {
    if rain_density <= 0xc8 {
        0
    } else if rain_density <= 0xfa {
        1
    } else if rain_density <= 0x258 {
        2
    } else {
        3
    }
}

/// The life of the smoke (`SpawnWheelSmoke`/`Smoke2`, `0x42ac40`/`0x42ad80`), from `v =
/// min(|speed|, 1000)`.
pub fn smoke_life(speed: i32, base: i32) -> i32 {
    let v = speed.abs().min(1000);
    let half = base / 2;
    // (base/2)·f + base/2, with f = (1000 − v)/1000
    (half as f32 * ((1000 - v) as f32 / 1000.0) + half as f32) as i32
}

/// The fixed alpha of the track effect squares: `SetAlpha(2, 0xffffffc8)` at `0x45d431` → `0xc8` =
/// 200.
pub const EFFECT_QUAD_ALPHA: u8 = 0xc8;

/// The step with which the drawing code skips effect entries (the detail level of the particles),
/// `FUN_004062d0`.
pub fn effect_step(mode_e0: i32, is_camera_car: bool) -> Option<usize> {
    let this_step = mode_e0 + if is_camera_car { 2 } else { 3 };
    (this_step != 5).then(|| this_step.max(1) as usize)
}

/// The entry of the particle UV in the table `0x6f43e0` (step `0x28`, with the 4 corners of the
/// rectangle in the first 4 `f32`).
pub fn particle_uv(kind: i32, material_texture_id: i32) -> i32 {
    match kind {
        SMOKE_KIND => 0x6a,
        SMOKE_KIND_2 => 0x68,
        SPRAY_KIND => 0x6b,
        0x3e4 => 0x6a,
        // The material types (0..=11) have the id in their own `SETMATERIAL`.
        _ => material_texture_id,
    }
}

/// The particle colour faded by the time of day (`FUN_004062d0`): `c' = c/2 + (c −
/// c/2)·_DAT_004a92b0`.
pub fn faded_particle_color(channel: u8, day_factor: f32) -> u8 {
    let half = (channel / 2) as f32;
    let rest = (channel - channel / 2) as f32;
    (half + rest * day_factor).round().clamp(0.0, 255.0) as u8
}

//
// 4. The rain (`DrawAmbientLayer`)
//

/// `DrawAmbientLayer` (`0x45b530`): only runs when the current weather condition has the `R` (rain)
/// column on.
pub fn environment_layer_runs(wcond_column_r: bool) -> bool {
    wcond_column_r
}

/// The step of the rain grid: `DAT_00706260` = the `RainDensity` column of `WCOND`.
pub const RAIN_GRID_STEP_PER_DEFAULT: u32 = 0x7d;

/// How many drops (textured quads) the rain layer may have at the same time: the table
/// `DAT_00706820` has `0x100` entries.
pub const RAIN_DROPS: usize = 0x100;

//
// Tests
//

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn opaque_runs_always() {
        for e in [
            PassState {
                fog: true,
                alpha_on_step: false,
                pass_1_polygons: 0,
                pause: true,
            },
            PassState::default(),
        ] {
            assert!(e.run(Pass::Opaque));
        }
    }

    #[test]
    fn alpha_pass_per_object_needs_from_three_doors() {
        let bom = PassState::default();
        assert!(bom.run(Pass::ObjectAlpha));

        let with_fog = PassState {
            fog: true,
            ..bom
        };
        assert!(!with_fog.run(Pass::ObjectAlpha));

        let without_step = PassState {
            alpha_on_step: false,
            ..bom
        };
        assert!(!without_step.run(Pass::ObjectAlpha));

        let without_polygons = PassState {
            pass_1_polygons: 0,
            ..bom
        };
        assert!(!without_polygons.run(Pass::ObjectAlpha));
    }

    #[test]
    fn accumulated_alpha_pass_only_does_not_run_in_pause() {
        assert!(PassState::default().run(Pass::AccumulatedAlpha));
        let in_pause = PassState {
            pause: true,
            ..PassState::default()
        };
        assert!(!in_pause.run(Pass::AccumulatedAlpha));
        assert!(in_pause.run(Pass::Opaque));
        assert!(in_pause.run(Pass::ObjectAlpha));
    }

    #[test]
    fn model_routine_is_chosen_by_material_d4() {
        // `0x458e91`–`0x458eaf`.
        assert_eq!(model_routine(0), Routine::Direct);
        assert_eq!(model_routine(1), Routine::Clip);
        assert_eq!(model_routine(0x40), Routine::Clip);
        assert_eq!(model_routine(0x10), Routine::Layered);
        assert_eq!(model_routine(0x50), Routine::Layered);
    }




    #[test]
    fn rain_intensity_class_uses_exe_three_thresholds() {
        // 0xc8 = 200, 0xfa = 250, 0x258 = 600 (0x48f668/0x48f67a/0x48f68c).
        assert_eq!(intensity_class(0), 0);
        assert_eq!(intensity_class(0xc8), 0);
        assert_eq!(intensity_class(0xc9), 1);
        assert_eq!(intensity_class(0xfa), 1);
        assert_eq!(intensity_class(0xfb), 2);
        assert_eq!(intensity_class(0x1f4), 2);
        assert_eq!(intensity_class(0x258), 2);
        assert_eq!(intensity_class(0x259), 3);
        assert_eq!(intensity_class(100_000), 3);
        assert_eq!(
            intensity_class(RAIN_GRID_STEP_PER_DEFAULT),
            0
        );
    }

    #[test]
    fn rain_spray_is_braked_by_class_and_by_frame_counter() {
        for f in 0..8 {
            assert!(spray_interval(0, f));
        }
        let exit: Vec<u32> = (0..8).filter(|f| spray_interval(3, *f)).collect();
        assert_eq!(exit, vec![0, 4]);
        let exit: Vec<u32> = (0..4).filter(|f| spray_interval(1, *f)).collect();
        assert_eq!(exit, vec![0, 2]);
    }

    #[test]
    fn smoke_lives_time_maximum_speed_half() {
        assert_eq!(smoke_life(0, 400), 400);
        assert_eq!(smoke_life(1000, 400), 200);
        assert_eq!(smoke_life(5000, 400), 200);
        assert_eq!(smoke_life(500, 400), 300);
        assert_eq!(smoke_life(-500, 400), smoke_life(500, 400));
    }

    #[test]
    fn particles_are_faded_by_day_hour() {
        assert_eq!(faded_particle_color(255, 1.0), 255);
        // 255 >> 1 = 127; 255 − 127 = 128; 127 + 128·0 = 127.
        assert_eq!(faded_particle_color(255, 0.0), 127);
        assert_eq!(faded_particle_color(0, 0.0), 0);
        assert_eq!(faded_particle_color(64, 1.0), 64);
        assert_eq!(faded_particle_color(64, 0.0), 32);
    }

    #[test]
    fn particle_lod_skips_1_in_2_or_1_in_3_and_withdraws_in_step_5() {
        assert_eq!(effect_step(0, true), Some(2));
        assert_eq!(effect_step(0, false), Some(3));
        assert_eq!(effect_step(1, true), Some(3));
        assert_eq!(effect_step(1, false), Some(4));
        assert_eq!(effect_step(2, false), None);
        assert_eq!(effect_step(3, true), None);
    }

    #[test]
    fn kinds_997_998_999_has_its_uv_fixed() {
        assert_eq!(particle_uv(SPRAY_KIND, 0), 0x6b);
        assert_eq!(particle_uv(SMOKE_KIND_2, 0), 0x68);
        assert_eq!(particle_uv(SMOKE_KIND, 0), 0x6a);
        for t in 0..=11 {
            assert_eq!(particle_uv(t, 42), 42);
        }
        assert_eq!(SPRAY_KIND, 0x3e5);
        assert_eq!(SMOKE_KIND_2, 0x3e6);
        assert_eq!(SMOKE_KIND, 0x3e7);
    }

    #[test]
    fn rain_only_runs_with_wcond_column_r() {
        assert!(environment_layer_runs(true));
        assert!(!environment_layer_runs(false));
    }
}
