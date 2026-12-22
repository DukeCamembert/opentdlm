//! **The track colour in a table the shader reads** (performance improvement).
//!
//! The original rebuilds the colour of every track vertex in every frame (`DrawObjectSprites` +
//! `FUN_0044fa50` with the headlights). In Bevy, changing a mesh colour sends the whole mesh to the
//! graphics card again, and each mesh costs about 14 µs: with Max Draw Distance and 800 meshes to
//! repaint, a frame went from 15 to 35–40 ms.
//!
//! Here the track meshes never change once built:
//! - each vertex has a fixed place in a table ([`TrackColors`]), written in the `x` of its colour;
//! - the table keeps the palette colour ([`TrackColors::base`], what the repaint writes) and the
//!   headlight ratio ([`TrackColors::ratio`], `L / 0x6fd404`, what the headlights write);
//! - the colour drawn is `base · ratio` (alpha from the base), the same sum that used to be written
//!   into the mesh;
//! - when something changes, the whole table goes to the card in a single buffer
//!   (`track_colors.wesl`).
//!
//! Without the table material (without Bevy's rendering, or with `LM24_TRACK_COLOR_TABLE=0` to
//! compare) the table still exists, but the colours go into the meshes, as before
//! ([`TrackColors::in_mesh`]).

use bevy::asset::uuid_handle;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::{Shader, ShaderRef};

const SHADER: Handle<Shader> = uuid_handle!("3f6a2c71-5d8e-4b19-a0c4-7e2b9d1f6a38");
const SOURCE: &str = include_str!("track_colors.wesl");

/// The part of the track material that reads the table.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone, Default)]
pub struct ColorTable {
    #[storage(100, read_only)]
    pub colors: Handle<ShaderBuffer>,
}

impl MaterialExtension for ColorTable {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}

/// The track material: the usual `StandardMaterial` with the vertex colour read from the table.
pub type TrackMaterial = ExtendedMaterial<StandardMaterial, ColorTable>;

/// The table of the track vertex colours (in the order of the places written into the meshes).
#[derive(Resource)]
pub struct TrackColors {
    pub buffer: Handle<ShaderBuffer>,
    /// The palette colour of each vertex (raw, RGBA): what the repaint writes.
    pub base: Vec<[f32; 4]>,
    /// The headlight light at each vertex (`L / 0x6fd404`; 1 = no headlight).
    pub ratio: Vec<f32>,
    /// The position of each vertex in u (`(v · 4096).round()`), for the headlights.
    pub positions: Vec<[i32; 3]>,
    /// There is a change still to send.
    pub dirty: bool,
    /// The colours go to the meshes' `ATTRIBUTE_COLOR` (the old path), not to the buffer.
    pub in_mesh: bool,
}

impl TrackColors {
    /// The colour drawn at vertex `i`.
    pub fn color(&self, i: usize) -> [f32; 4] {
        drawn_color(self.base[i], self.ratio[i])
    }

    /// The colours drawn, in table order.
    pub fn drawn(&self) -> Vec<[f32; 4]> {
        self.base.iter().zip(&self.ratio).map(|(&b, &r)| drawn_color(b, r)).collect()
    }
}

/// The palette colour with the headlight light: `[r·k, g·k, b·k, a]` (`k` = the ratio), the same sum
/// that was done in the mesh.
pub fn drawn_color(base: [f32; 4], ratio: f32) -> [f32; 4] {
    [base[0] * ratio, base[1] * ratio, base[2] * ratio, base[3]]
}

/// Place `i` of the table, as it goes in the vertex colour (the `x`; alpha stays 1 for anything that
/// reads the colour alpha without the table).
pub fn place_in_color(i: u32) -> [f32; 4] {
    [i as f32, 0.0, 0.0, 1.0]
}

/// How many times the table was sent to the card (for measurements).
pub static TABLE_UPLOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Registers the track material and the upload of the table.
pub struct TrackColorsPlugin;

impl Plugin for TrackColorsPlugin {
    fn build(&self, app: &mut App) {
        // Without rendering (tests with `MinimalPlugins`) the track keeps the colour in the mesh.
        if !app.world().contains_resource::<Assets<Shader>>() {
            return;
        }
        let _ = app
            .world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(&SHADER, Shader::from_wesl(SOURCE, "embedded://lm24_render_bevy/track_colors.wesl"));
        app.add_plugins(MaterialPlugin::<TrackMaterial>::default())
            .add_systems(PostUpdate, upload_table);
    }
}

/// With any change, writes the drawn colours into the buffer (same size: Bevy only copies the data
/// into the buffer already on the card, and the materials are not rebuilt). With
/// [`TrackColors::in_mesh`], rewrites the colour of every track mesh (slow: only for comparison).
pub fn upload_table(
    colors: Option<ResMut<TrackColors>>,
    buffers: Option<ResMut<Assets<ShaderBuffer>>>,
    mesh_list: Query<(&crate::CellColor, &Mesh3d)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
) {
    let Some(mut c) = colors else { return };
    if !c.dirty {
        return;
    }
    c.dirty = false;
    if c.in_mesh {
        let Some(mut meshes) = meshes else { return };
        for (cc, m) in &mesh_list {
            let Some(mut m) = meshes.get_mut(&m.0) else { continue };
            let places = cc.start as usize..(cc.start + cc.count) as usize;
            let colors: Vec<[f32; 4]> = places.map(|i| c.color(i)).collect();
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        }
        TABLE_UPLOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    let Some(mut buffers) = buffers else { return };
    let Some(mut b) = buffers.get_mut(&c.buffer) else { return };
    let Some(target) = b.cast_slice_mut::<[f32; 4]>() else { return };
    for (i, d) in target.iter_mut().enumerate().take(c.base.len()) {
        *d = c.color(i);
    }
    TABLE_UPLOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The new table buffer with the colours `colors` (at least one place: the card does not accept an
/// empty buffer).
pub fn table_buffer(colors: &[[f32; 4]]) -> ShaderBuffer {
    let mut v = colors.to_vec();
    if v.is_empty() {
        v.push([1.0; 4]);
    }
    ShaderBuffer::from(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_color_is_base_times_ratio_keeping_alpha() {
        assert_eq!(drawn_color([0.5, 0.25, 1.0, 1.0], 1.0), [0.5, 0.25, 1.0, 1.0]);
        assert_eq!(drawn_color([0.5, 0.25, 1.0, 1.0], 2.0), [1.0, 0.5, 2.0, 1.0]);
    }

    #[test]
    fn place_fits_exactly_in_the_color() {
        for i in [0u32, 1, 80_000, (1 << 24) - 1] {
            assert_eq!(place_in_color(i)[0] as u32, i);
        }
    }
}
