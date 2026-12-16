//! Blending in gamma space, like the original's Direct3D.
//!
//! The original `d3ddll.dll` writes bytes to the screen and blends byte by byte: `SetAlpha(1)` is
//! `src·a + dst·(1 − a)`, mode 2 is `dst + src·a` and mode 3 is `dst·(1 − src)`, all on the values
//! the monitor shows. Bevy blends in linear space. To match the original, the target is
//! `Rgba8Unorm` and holds the byte as is, textures are sampled without decoding, and colours enter
//! as byte/255 ("raw colours"). The final blit decodes the stored gamma values.

use bevy::camera::CompositingSpace;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::{ExtractedView, ResolveCompositingSpaces, ResolvedCompositingSpace};
use bevy::render::{Render, RenderApp, RenderSystems};

/// Format of the textures drawn to the raw target: the sampled byte is the one in the game file.
pub const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

/// An opaque raw colour (byte/255 per channel).
pub fn rgb(r: f32, g: f32, b: f32) -> Color {
    Color::linear_rgb(r, g, b)
}

/// A raw colour with alpha.
pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color::linear_rgba(r, g, b, a)
}

/// A raw colour from bytes.
pub fn rgba_u8(r: u8, g: u8, b: u8, a: u8) -> Color {
    rgba(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        f32::from(a) / 255.0,
    )
}

/// An opaque raw colour from bytes.
pub fn rgb_u8(r: u8, g: u8, b: u8) -> Color {
    rgba_u8(r, g, b, 255)
}

/// A vertex's raw colour (`Mesh::ATTRIBUTE_COLOR`), from bytes.
pub fn vertex_u8(r: u8, g: u8, b: u8, a: u8) -> [f32; 4] {
    [r, g, b, a].map(|v| f32::from(v) / 255.0)
}

/// Restores [`CompositingSpace::Srgb`] on views with an `Rgba8Unorm` target (the race stack), so
/// the final blit decodes the stored gamma values.
pub struct MixInGamaPlugin;

impl Plugin for MixInGamaPlugin {
    fn build(&self, app: &mut App) {
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(
                Render,
                restore_srgb
                    .in_set(RenderSystems::CreateViews)
                    .after(ResolveCompositingSpaces),
            );
        }
    }
}

fn restore_srgb(mut seen: Query<(&ExtractedView, &mut ResolvedCompositingSpace)>) {
    for (v, mut r) in &mut seen {
        if v.target_format == FORMAT && r.0.is_none() {
            r.0 = Some(CompositingSpace::Srgb);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_color_guard_byte_without_conversion() {
        let c = LinearRgba::from(rgba_u8(0x80, 0x20, 0xff, 0x40));
        assert_eq!(
            c.to_f32_array(),
            [128.0 / 255.0, 32.0 / 255.0, 1.0, 64.0 / 255.0]
        );
        assert_eq!(vertex_u8(255, 0, 51, 255), [1.0, 0.0, 0.2, 1.0]);
    }

    /// Draws without a window to an image and reads the pixels. A `Camera3d` with
    /// [`MixInGamaPlugin`] must blend like D3D, byte by byte:
    /// - Mode 2 (`SRCALPHA/ONE`): `200 + 36·128/255 = 218`. Linear blending would give about 205.
    /// - Mode 1 (`SRCALPHA/INVSRCALPHA`): `200·(1 − 128/255) + 255·128/255 ≈ 228`. Linear would
    ///   give about 233.
    ///
    /// Needs a GPU; run with `-- --ignored`.
    #[test]
    #[ignore = "needs a GPU (windowless drawing)"]
    fn mix_is_in_bytes_how_d3d() {
        assert_eq!(
            pixel_with(AlphaMode::Add, rgba_u8(36, 36, 36, 128), None),
            [218, 218, 218]
        );
        let b = pixel_with(AlphaMode::Blend, rgba_u8(255, 255, 255, 128), None);
        assert!(b.iter().all(|v| (227..=228).contains(v)), "{b:?}");
        // The HUD (Bevy UI on the same camera) with a raw colour comes out with the given byte.
        let ui = pixel_with(AlphaMode::Opaque, Color::BLACK, Some((rgb_u8(100, 150, 50), false)));
        assert_eq!(ui, [100, 150, 50]);
        // The HUD on a separate `Camera2d` over the 3D one (the race's `UiCamera`): same byte, and
        // half transparency blends in gamma: `200·(1 − 128/255) + 100·128/255 ≈ 150`.
        let ui2 = pixel_with(AlphaMode::Opaque, rgb_u8(200, 200, 200), Some((rgb_u8(100, 150, 50), true)));
        assert_eq!(ui2, [100, 150, 50]);
        let half = pixel_with(AlphaMode::Opaque, rgb_u8(200, 200, 200), Some((rgba_u8(100, 100, 100, 128), true)));
        assert!(half.iter().all(|v| (149..=150).contains(v)), "{half:?}");
    }

    #[derive(Resource, Default)]
    struct Read(Option<Vec<u8>>);

    fn pixel_with(mode: AlphaMode, color: Color, ui: Option<(Color, bool)>) -> [u8; 3] {
        use bevy::camera::RenderTarget;
        use bevy::core_pipeline::tonemapping::Tonemapping;
        use bevy::render::gpu_readback::{Readback, ReadbackComplete};
        use bevy::render::render_resource::TextureUsages;
        use bevy::window::ExitCondition;
        const L: u32 = 64;
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>(),
        )
        .add_plugins(MixInGamaPlugin)
        .insert_resource(ClearColor(Color::srgb_u8(200, 200, 200)))
        .init_resource::<Read>();
        app.finish();
        app.cleanup();
        let mut img = Image::new_target_texture(L, L, TextureFormat::Rgba8UnormSrgb, None);
        img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let h = app.world_mut().resource_mut::<Assets<Image>>().add(img);
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Rectangle::new(10.0, 10.0));
        let mat = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: color,
                unlit: true,
                alpha_mode: mode,
                ..default()
            });
        let w = app.world_mut();
        let camera = w
            .spawn((
                Camera3d::default(),
                RenderTarget::Image(h.clone().into()),
                Tonemapping::None,
                CompositingSpace::Srgb,
                Msaa::Off,
                Transform::from_xyz(0.0, 0.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
            ))
            .id();
        if let Some((c, part)) = ui {
            let target = if part {
                w.spawn((
                    Camera2d,
                    RenderTarget::Image(h.clone().into()),
                    Camera {
                        order: 1,
                        clear_color: ClearColorConfig::None,
                        ..default()
                    },
                    CompositingSpace::Srgb,
                    Tonemapping::None,
                    Msaa::Off,
                    bevy::camera::visibility::RenderLayers::layer(31),
                ))
                .id()
            } else {
                camera
            };
            w.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(c),
                bevy::ui::UiTargetCamera(target),
            ));
        }
        w.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::default()));
        w.spawn(Readback::texture(h))
            .observe(|e: On<ReadbackComplete>, mut read: ResMut<Read>| {
                read.0 = Some(e.data.clone());
            });
        // Pipelines compile in the background: only a readback after many frames counts.
        for _ in 0..400 {
            app.update();
        }
        if let Some(d) = app.world().resource::<Read>().0.as_ref() {
            // 64 px × 4 B = 256 B per row (no padding); the centre pixel.
            let i = ((L / 2) * L * 4 + (L / 2) * 4) as usize;
            return [d[i], d[i + 1], d[i + 2]];
        }
        panic!("no GPU readback");
    }
}
