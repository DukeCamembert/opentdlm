//! **Drawing**: two panel choices that do not rebuild the scene. Tool-only: the installed game
//! reaches neither.
//!
//! - **The edges**: Bevy's `WireframeConfig::global` draws the edges of every triangle over the
//!   whole scene.
//! - **The filtering**: the translator (`lm24_render_bevy`) creates the textures with the bilinear
//!   filter and a single level (no mipmaps); off, the sampler switches to the nearest pixel
//!   (`Nearest`).

use bevy::image::{ImageFilterMode, ImageSampler};
use bevy::pbr::wireframe::WireframeConfig;
use bevy::prelude::*;

use crate::state::State;

/// Turns the edges of the whole scene on or off.
pub fn wireframe(state: Res<State>, config: Option<ResMut<WireframeConfig>>) {
    let Some(mut config) = config else {
        return;
    };
    if config.global != state.wireframe {
        config.global = state.wireframe;
        config.default_color = Color::WHITE;
    }
}

/// The filter the textures get with filtering on or off.
pub fn filter(bilinear: bool) -> ImageFilterMode {
    if bilinear {
        ImageFilterMode::Linear
    } else {
        ImageFilterMode::Nearest
    }
}

/// Changes the filter of the scene textures when the choice changes and after each build (new
/// textures are born bilinear). Only touches images with their own sampler (the translator's) and
/// only those with another filter.
pub fn filtering(
    state: Res<State>,
    mut images: ResMut<Assets<Image>>,
    mut applied: Local<Option<(bool, u32)>>,
) {
    let now = (state.bilinear, state.builds);
    if *applied == Some(now) {
        return;
    }
    // Before the first switch, with everything bilinear, there is nothing to change.
    if applied.is_none() && state.bilinear {
        *applied = Some(now);
        return;
    }
    *applied = Some(now);
    let f = filter(state.bilinear);
    let ids: Vec<AssetId<Image>> = images
        .iter()
        .filter(|(_, i)| matches!(&i.sampler, ImageSampler::Descriptor(s) if s.mag_filter != f || s.min_filter != f))
        .map(|(id, _)| id)
        .collect();
    for id in ids {
        if let Some(mut i) = images.get_mut(id) {
            if let ImageSampler::Descriptor(s) = &mut i.sampler {
                s.mag_filter = f;
                s.min_filter = f;
                s.mipmap_filter = f;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtering_off_is_the_nearest_pixel() {
        assert_eq!(filter(true), ImageFilterMode::Linear);
        assert_eq!(filter(false), ImageFilterMode::Nearest);
    }
}
