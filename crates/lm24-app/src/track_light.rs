//! The track colour in each frame (`DrawObjectSprites` `0x45fa90`: `FUN_0045f780` +
//! `FUN_0045e870`).
//!
//! The original rebuilds the palette of each cell in every frame with the light left by the clock
//! (`FUN_004669e0`): the sun `0x6fd8f8/8fe/904`, the scene base `0x6fd90a..` and the tint
//! `0x6fd940`. Here only the visible cells whose light changed are repainted: the vertex colours of
//! the meshes with [`CellColor`] are written into the colour table ([`TrackColors::base`]; the meshes
//! do not change).

use bevy::prelude::*;
use lm24_engine::car::drawing_sun;
use lm24_engine::render::{clock_direction, clock_light, color_lit_palette};
use lm24_engine::world::CellColors;
use lm24_render_bevy::track_colors::TrackColors;
use lm24_render_bevy::{vertex_color, CellColor};

/// What the clock gives the track: the sun (`sky`), the scene base (`sun`), the tint (`fog`) and
/// the darkness used for the ambient.
pub type LightKey = ([u16; 3], [i16; 3], [u8; 3], Option<i32>);

/// The colours of each cell (in stream order), the track normals and the ambient.
#[derive(Resource)]
pub struct TrackLight {
    pub colors: Vec<CellColors>,
    pub normal: Vec<[i16; 3]>,
    pub environment: i32,
    last: Option<LightKey>,
    /// Per cell, the light its meshes are painted with.
    painted: Vec<Option<LightKey>>,
}

impl TrackLight {
    pub fn new(world: &lm24_engine::world::World) -> Self {
        Self {
            colors: world.track.cells.iter().map(|c| c.colors.clone()).collect(),
            normal: world.track.normal.clone(),
            environment: world
                .weather
                .track_environment
                .unwrap_or(lm24_engine::render::DEFAULT_TRACK_ENVIRONMENT),
            last: None,
            painted: vec![None; world.track.cells.len()],
        }
    }

    /// The cells to repaint with the light `key`: those in `visible` (all of them, without culling)
    /// last painted with another light.
    fn by_repaint(
        &mut self,
        key: LightKey,
        visible: Option<&std::collections::HashSet<usize>>,
    ) -> Vec<usize> {
        let old = |l: &Self, c: usize| l.painted.get(c).is_some_and(|p| *p != Some(key));
        let v: Vec<usize> = match visible {
            Some(v) => v.iter().copied().filter(|&c| old(self, c)).collect(),
            None => (0..self.painted.len()).filter(|&c| old(self, c)).collect(),
        };
        for &c in &v {
            self.painted[c] = Some(key);
        }
        v
    }

    /// The palette of the cell with the clock light `key`.
    pub fn palette(&self, cell: usize, key: LightKey) -> Option<Vec<[u8; 3]>> {
        let (sky, sun, ink, environment) = key;
        let environment = environment.unwrap_or(self.environment);
        let light = clock_light(sky);
        let base = drawing_sun(clock_direction(sun));
        let c = self.colors.get(cell)?;
        Some(color_lit_palette(c, &self.normal, base, &light, environment, ink))
    }

    /// The palettes of all cells with the clock light `key`.
    #[cfg(test)]
    pub fn palettes(&self, key: LightKey) -> Vec<Vec<[u8; 3]>> {
        (0..self.colors.len()).filter_map(|c| self.palette(c, key)).collect()
    }
}

/// The clock light used by the track and the cars, or `None` before the first calculation.
pub fn clock_key(r: &crate::frame::Clock) -> Option<LightKey> {
    let environment = if r.scale > 0 {
        r.environment.map(|a| a + (i32::from(r.dark) >> 1))
    } else {
        None
    };
    (r.dark != 0).then_some((r.sky, r.sun, r.fog, environment))
}

/// How many track meshes [`repaint_track`] has repainted (for measurements).
pub static REPAINTED_MESHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Repaints the meshes of the visible cells that still have another clock light.
pub fn repaint_track(
    light: Option<ResMut<TrackLight>>,
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    mesh_list: Query<&CellColor>,
    table: Option<ResMut<TrackColors>>,
) {
    let _stopwatch = crate::fps_counter::stopwatch(crate::fps_counter::Part::Colouring);
    let (Some(mut l), Some(d), Some(mut table)) = (light, drawing, table) else {
        return;
    };
    let Some(key) = clock_key(&d.frame_link.clock) else {
        return;
    };
    if l.last != Some(key) {
        l.last = Some(key);
        println!(
            "track light: repainting with sun {:?}, base {:?}, tint {:?} and ambient {:?} (dark {})",
        key.0, key.1, key.2, key.3, d.frame_link.clock.dark
        );
    }
    let palettes: std::collections::HashMap<usize, Vec<[u8; 3]>> = l
        .by_repaint(key, d.last.visible_cells.as_ref())
        .into_iter()
        .filter_map(|c| Some((c, l.palette(c, key)?)))
        .collect();
    if palettes.is_empty() {
        return;
    }
    for cc in &mesh_list {
        let Some(t) = palettes.get(&cc.cell) else { continue };
        let start = cc.start as usize;
        let n = cc.indices.len().min(cc.count as usize);
        let Some(base) = table.base.get_mut(start..start + n) else { continue };
        for (b, &i) in base.iter_mut().zip(&cc.indices) {
            *b = vertex_color(t.get(i as usize).copied().unwrap_or([0, 0, 0]));
        }
        table.dirty = true;
        REPAINTED_MESHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_darkens_with_clock() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            println!("[skip] no game installation");
            return;
        };
        let l = TrackLight::new(&world);
        let sun = [-1000, -2800, 500];
        let day = l.palettes(([255 << 6; 3], sun, [128; 3], None));
        let night = l.palettes(([63 << 6; 3], sun, [32; 3], None));
        let sum = |p: &Vec<Vec<[u8; 3]>>| -> u64 {
            p.iter().flatten().map(|c| c.iter().map(|&v| u64::from(v)).sum::<u64>()).sum()
        };
        assert_eq!(day.len(), world.track.cells.len());
        assert!(sum(&night) < sum(&day), "night {} day {}", sum(&night), sum(&day));
        let equal = lm24_engine::render::cell_palettes(
            &world.track,
            &clock_light([255 << 6; 3]),
            clock_direction(sun),
            l.environment,
            [128; 3],
        );
        assert_eq!(day, equal);
    }

    #[test]
    fn with_light_scale_environment_sum_half() {
        let mut r = crate::frame::Clock::new(0, 0, 0, 120);
        r.dark = 200;
        r.scale_light(0);
        assert_eq!(clock_key(&r).and_then(|c| c.3), Some(100 + 100));
        r.scale = 0;
        assert_eq!(clock_key(&r).and_then(|c| c.3), None);
    }

    #[test]
    fn before_first_computation_has_no_light() {
        let r = crate::frame::Clock::new(0, 0, 0, 0);
        assert_eq!(clock_key(&r), None);
    }
}

/// **The track's 2nd pass** (the lit windows and signs, `FUN_0044fa50` `0x44fe0b..0x44feb6`): the
/// 2nd texture with white vertices and `SetAlpha(1, 0x6c9c7c)`, the normal blend with alpha
/// `0x6c9c7c = 255 - 0x6fd79c` (`Main_Temporal` `0x466edd`), and only with `0x6c9c7c > 0`. Alpha 0
/// shows nothing, like the original that does not draw it.
pub fn light_the_lit_pass(
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    lit: Option<Res<lm24_render_bevy::LitPassMaterials>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<Option<u8>>,
) {
    let (Some(d), Some(lit)) = (drawing, lit) else {
        *last = None;
        return;
    };
    let darkness = lit_pass_alpha(d.frame_link.clock.dark);
    if *last == Some(darkness) && !lit.is_changed() {
        return;
    }
    if last.is_none() {
        println!("track lit pass: {} materials, darkness {darkness}", lit.0.len());
    }
    *last = Some(darkness);
    for m in &lit.0 {
        if let Some(mut m) = materials.get_mut(m) {
            m.base_color = lm24_render_bevy::raw_color::rgba(1.0, 1.0, 1.0, f32::from(darkness) / 255.0);
        }
    }
}

/// `0x6c9c7c` from light `0x6fd79c` (the clock's `dark`).
pub fn lit_pass_alpha(light_6fd79c: u8) -> u8 {
    255 - light_6fd79c
}

#[cfg(test)]
mod lit_pass_tests {
    #[test]
    fn the_lit_pass_vanishes_by_day_and_lights_at_night() {
        assert_eq!(super::lit_pass_alpha(255), 0);
        assert_eq!(super::lit_pass_alpha(4), 251);
    }
}
