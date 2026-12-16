//! Additive blending in the UI: `SetAlpha(2, a)` of `d3ddll.dll` (`0x10007940`) for HUD pieces.
//!
//! The original's mode 2 is `SRCBLEND = SRCALPHA`, `DESTBLEND = ONE`, and `DrawPrim` sets each
//! vertex alpha to `a`: the screen becomes `destination + color·a/255`, byte by byte. Bevy's UI
//! only does alpha blending, so [`SumInUi`] is a [`UiMaterial`] that replaces the `BlendState`.

use bevy::asset::{load_internal_asset, uuid_handle};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, RenderPipelineDescriptor,
};
use bevy::shader::{Shader, ShaderRef};
use bevy::ui_render::prelude::{UiMaterial, UiMaterialKey, UiMaterialPlugin};

/// The additive shader (embedded in the binary).
const SHADER: Handle<Shader> = uuid_handle!("6b2f1d8e-3c4a-4e57-9a61-0f2d7c5b9e13");

/// The `BlendState` of `d3ddll` mode 2: colour = `src·srcα + dst`; target alpha unchanged.
pub const SUM: BlendState = BlendState {
    color: BlendComponent {
        src_factor: BlendFactor::SrcAlpha,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    },
    alpha: BlendComponent {
        src_factor: BlendFactor::Zero,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    },
};

/// A texture rectangle added to the screen with a colour and an alpha (`SetAlpha(2, a)`).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SumInUi {
    /// The raw colour (`raw_color::rgba_u8`) with alpha `a/255`, in `[0, 1]` per channel.
    #[uniform(0)]
    pub color: Vec4,
    /// The texture rectangle, in UV: `(u0, v0, u1, v1)`.
    #[uniform(0)]
    pub rect: Vec4,
    /// The texture (the HUD `.tex`).
    #[texture(1)]
    #[sampler(2)]
    pub texture: Handle<Image>,
}

impl SumInUi {
    /// The piece with its colour in raw bytes and the alpha `a` of `SetAlpha(2, a)`.
    pub fn from_bytes(texture: Handle<Image>, rect: [f32; 4], (r, g, b): (u8, u8, u8), a: u8) -> Self {
        Self {
            color: Vec4::new(
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
                f32::from(a) / 255.0,
            ),
            rect: Vec4::from_array(rect),
            texture,
        }
    }
}

impl UiMaterial for SumInUi {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn specialize(descriptor: &mut RenderPipelineDescriptor, _key: UiMaterialKey<Self>) {
        if let Some(f) = descriptor.fragment.as_mut() {
            for t in f.targets.iter_mut().flatten() {
                t.blend = Some(SUM);
            }
        }
    }
}

/// Registers the additive shader and material.
pub struct SumInUiPlugin;

impl Plugin for SumInUiPlugin {
    fn build(&self, app: &mut App) {
        // Without the graphics side (tests with `MinimalPlugins`) there are no shaders and no UI.
        if !app.world().contains_resource::<Assets<Shader>>() {
            return;
        }
        load_internal_asset!(app, SHADER, "ui_add.wgsl", Shader::from_wgsl);
        app.add_plugins(UiMaterialPlugin::<SumInUi>::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw_color::{MixInGamaPlugin, FORMAT};
    use bevy::camera::CompositingSpace;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    /// Additive UI over a screen at `200`: a white glyph with colour `36` and `a = 128` gives `200
    /// + 36·128/255 = 218` (D3D mode 2). UI alpha blending would give about 118.
    ///
    /// Needs a GPU; run with `-- --ignored`.
    #[test]
    #[ignore = "needs a GPU (windowless drawing)"]
    fn sum_in_ui_and_from_mode_2_d3d() {
        assert_eq!(pixel_with_sum((36, 36, 36), 128), [218, 218, 218]);
        // Saturates at 255 like the D3D byte.
        assert_eq!(pixel_with_sum((0x80, 0x80, 0x80), 255), [255, 255, 255]);
    }

    #[derive(Resource, Default)]
    struct Read(Option<Vec<u8>>);

    fn pixel_with_sum(color: (u8, u8, u8), a: u8) -> [u8; 3] {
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
        .add_plugins((MixInGamaPlugin, SumInUiPlugin))
        .insert_resource(ClearColor(Color::srgb_u8(200, 200, 200)))
        .init_resource::<Read>();
        app.finish();
        app.cleanup();
        let mut img = Image::new_target_texture(L, L, TextureFormat::Rgba8UnormSrgb, None);
        img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let h = app.world_mut().resource_mut::<Assets<Image>>().add(img);
        let white = app.world_mut().resource_mut::<Assets<Image>>().add(Image::new_fill(
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[255, 255, 255, 255],
            FORMAT,
            default(),
        ));
        let mat = app
            .world_mut()
            .resource_mut::<Assets<SumInUi>>()
            .add(SumInUi::from_bytes(white, [0.0, 0.0, 1.0, 1.0], color, a));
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
        w.spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            MaterialNode(mat),
            bevy::ui::UiTargetCamera(camera),
        ));
        w.spawn(Readback::texture(h))
            .observe(|e: On<ReadbackComplete>, mut read: ResMut<Read>| {
                read.0 = Some(e.data.clone());
            });
        for _ in 0..400 {
            app.update();
        }
        if let Some(d) = app.world().resource::<Read>().0.as_ref() {
            let i = ((L / 2) * L * 4 + (L / 2) * 4) as usize;
            return [d[i], d[i + 1], d[i + 2]];
        }
        panic!("no GPU readback");
    }
}
