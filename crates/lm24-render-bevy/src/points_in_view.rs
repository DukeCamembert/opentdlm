//! Is the sun in view? The equivalent of `TestPointDrawn` in `d3ddll.dll` (`0x10008190`).
//!
//! The original reads 5 screen pixels right after the sky and again at the end of the frame: the
//! ones that did not change are those the scene does not cover (0 to 5). Here a compute shader
//! reads the depth at those 5 pixels after the scene is drawn and counts the ones with only sky
//! behind them. The answer arrives from the GPU 1 to 3 frames later.

use bevy::asset::uuid_handle;
use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::gpu_readback::{Readback, ReadbackComplete};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    storage_buffer, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};
use bevy::render::view::ViewDepthStencilTexture;
use bevy::render::{RenderApp, RenderStartup};
use bevy::shader::Shader;

/// `[without MSAA, with MSAA]`: same source with the texture type swapped (Bevy 0.20 no longer
/// handles `#ifdef` in WGSL).
const SHADERS: [Handle<Shader>; 2] = [
    uuid_handle!("0d7c6a54-91f3-4f0b-8f5d-3a1e52b7c8d4"),
    uuid_handle!("0d7c6a54-91f3-4f0b-8f5d-3a1e52b7c8d5"),
];
const SHADER_SOURCE: &str = include_str!("points_in_view.wgsl");

/// The `(dx, dy)` of the 5 pixels around the sun (`0x100081fc..0x10008258`), at 640×480.
pub const DEVIATIONS: [[f32; 2]; 5] = [[-5.0, -15.0], [15.0, -5.0], [0.0, 0.0], [-15.0, 5.0], [5.0, 15.0]];

/// The frame's request: the 5 points as a fraction of the view (`0..1`, y down) and the depth from
/// which it is sky, as a z-buffer value (Bevy's infinite reversed z: `near / depth`). `None` = the
/// sun is off screen and nothing is asked.
#[derive(Resource, ExtractResource, Clone, Copy, Debug, Default)]
#[extract_app(RenderApp)]
pub struct SunQuestion(pub Option<([Vec2; 5], f32)>);

/// The last answer: how many of the 5 points are in view.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewPoints(pub i32);

#[derive(Resource, ExtractResource, Clone)]
#[extract_app(RenderApp)]
struct ResponseBuffer(Handle<ShaderBuffer>);

#[derive(ShaderType, Clone, Copy, Default)]
struct Request {
    points: [Vec4; 5],
    limit: Vec4,
}

#[derive(Resource)]
struct Pipes {
    /// `[without MSAA, com MSAA]`.
    modes: [(BindGroupLayoutDescriptor, CachedComputePipelineId); 2],
}

/// The `Camera3d` with its depth texture readable by the shader.
pub fn camera_that_if_leaves_read() -> Camera3d {
    Camera3d {
        depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING).into(),
        ..default()
    }
}

pub struct ViewPointsPlugin;

impl Plugin for ViewPointsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SunQuestion>().init_resource::<ViewPoints>();
        // Without the graphics side (tests with `MinimalPlugins`) nobody answers: it stays 0.
        if app.get_sub_app(RenderApp).is_none() {
            return;
        }
        let with_msaa = SHADER_SOURCE.replace(": texture_depth_2d", ": texture_depth_multisampled_2d");
        let mut shaders = app.world_mut().resource_mut::<Assets<Shader>>();
        for (h, font) in SHADERS.iter().zip([SHADER_SOURCE.to_string(), with_msaa]) {
            let _ = shaders.insert(h, Shader::from_wgsl(font, "points_in_view.wgsl"));
        }
        app.add_plugins((
            ExtractResourcePlugin::<SunQuestion>::default(),
            ExtractResourcePlugin::<ResponseBuffer>::default(),
        ))
        .add_systems(Startup, prepare_response);
        if let Some(r) = app.get_sub_app_mut(RenderApp) {
            r.add_systems(RenderStartup, prepare_pipes)
                .add_systems(Core3d, question.in_set(Core3dSystems::EarlyPostProcess));
        }
    }
}

fn prepare_response(mut commands: Commands, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let mut b = ShaderBuffer::from(vec![0u32; 4]);
    b.buffer_usage |= BufferUsages::COPY_SRC;
    let h = buffers.add(b);
    commands.spawn(Readback::buffer(h.clone())).observe(
        |e: On<ReadbackComplete>, mut r: ResMut<ViewPoints>| {
            let d: Vec<u32> = e.to_shader_type();
            r.0 = d.first().map_or(0, |&n| n as i32);
        },
    );
    commands.insert_resource(ResponseBuffer(h));
}

fn prepare_pipes(mut commands: Commands, cache: Res<PipelineCache>) {
    let mode = |msaa: bool| {
        let l = if msaa {
            BindGroupLayoutEntries::sequential(
                ShaderStages::COMPUTE,
                (
                    uniform_buffer::<Request>(false),
                    texture_depth_2d_multisampled(),
                    storage_buffer::<Vec<u32>>(false),
                ),
            )
        } else {
            BindGroupLayoutEntries::sequential(
                ShaderStages::COMPUTE,
                (
                    uniform_buffer::<Request>(false),
                    texture_depth_2d(),
                    storage_buffer::<Vec<u32>>(false),
                ),
            )
        };
        let layout = BindGroupLayoutDescriptor::new("points_in_view", &l);
        let id = cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some("points_in_view".into()),
            layout: vec![layout.clone()],
            shader: SHADERS[usize::from(msaa)].clone(),
            ..default()
        });
        (layout, id)
    };
    commands.insert_resource(Pipes {
        modes: [mode(false), mode(true)],
    });
}

#[allow(clippy::too_many_arguments)]
fn question(
    // Only on the main camera (the last one): the [`crate::LayerCamera`]s draw before it.
    view: ViewQuery<(&ExtractedCamera, &ViewDepthStencilTexture, &Msaa), Without<crate::LayerCamera>>,
    q: Option<Res<SunQuestion>>,
    pipes: Option<Res<Pipes>>,
    response: Option<Res<ResponseBuffer>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    cache: Res<PipelineCache>,
    sign: Res<RenderDevice>,
    row: Res<RenderQueue>,
    mut ctx: RenderContext,
) {
    let (camera, depth, msaa) = view.into_inner();
    let (Some(q), Some(pipes), Some(response)) = (q, pipes, response) else {
        return;
    };
    let Some((points, sky)) = q.0 else { return };
    let Some(target) = camera.physical_target_size else { return };
    let (origin, size) = match &camera.viewport {
        Some(v) => (v.physical_position.as_vec2(), v.physical_size.as_vec2()),
        None => (Vec2::ZERO, target.as_vec2()),
    };
    let (layout, id) = &pipes.modes[usize::from(msaa.samples() > 1)];
    let (Some(tube), Some(output)) = (cache.get_compute_pipeline(*id), buffers.get(&response.0)) else {
        return;
    };
    let mut u = UniformBuffer::from(Request {
        points: points.map(|p| {
            let p = origin + (p * size).clamp(Vec2::ZERO, size - Vec2::ONE);
            p.extend(0.0).extend(0.0)
        }),
        limit: Vec4::new(sky, 0.0, 0.0, 0.0),
    });
    u.write_buffer(&sign, &row);
    let Some(u) = u.binding() else { return };
    let group = sign.create_bind_group(
        "points_in_view",
        &cache.get_bind_group_layout(layout),
        &BindGroupEntries::sequential((
            u,
            &depth.texture().create_view(&TextureViewDescriptor {
                aspect: TextureAspect::DepthOnly,
                ..default()
            }),
            output.buffer.as_entire_buffer_binding(),
        )),
    );
    let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor {
        label: Some("points_in_view"),
        timestamp_writes: None,
    });
    pass.set_pipeline(tube);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups(1, 1, 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a window: a cube in the middle of the screen covers the middle points; beside it the
    /// "sky" is visible.
    ///
    /// Needs a GPU; run with `-- --ignored`.
    #[test]
    #[ignore = "needs a GPU (windowless drawing)"]
    fn covered_points_by_scene_do_not_count() {
        for msaa in [Msaa::Off, Msaa::Sample4] {
            let middle = [Vec2::splat(0.5); 5];
            let corner = [Vec2::splat(0.02); 5];
            let mut two = middle;
            two[1] = corner[0];
            two[4] = corner[0];
            assert_eq!(count(middle, msaa), 0, "{msaa:?}");
            assert_eq!(count(corner, msaa), 5, "{msaa:?}");
            assert_eq!(count(two, msaa), 2, "{msaa:?}");
        }
    }

    fn count(points: [Vec2; 5], msaa: Msaa) -> i32 {
        use bevy::camera::RenderTarget;
        use bevy::window::ExitCondition;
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
        .add_plugins(ViewPointsPlugin);
        app.finish();
        app.cleanup();
        let img = Image::new_target_texture(64, 64, TextureFormat::Rgba8UnormSrgb, None);
        let h = app.world_mut().resource_mut::<Assets<Image>>().add(img);
        let hub = app.world_mut().resource_mut::<Assets<Mesh>>().add(Cuboid::default());
        let mat = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial { unlit: true, ..default() });
        // The "sky": a plane at the back, which also writes depth.
        let plane = app.world_mut().resource_mut::<Assets<Mesh>>().add(Rectangle::new(900.0, 900.0));
        let w = app.world_mut();
        w.spawn((Mesh3d(hub), MeshMaterial3d(mat.clone()), Transform::default()));
        w.spawn((Mesh3d(plane), MeshMaterial3d(mat), Transform::from_xyz(0.0, 0.0, -200.0)));
        w.spawn((
            camera_that_if_leaves_read(),
            RenderTarget::Image(h.into()),
            msaa,
            Transform::from_xyz(0.0, 0.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
        ));
        // Bevy's `near` = 0.1; the sky starts at 100.
        w.insert_resource(SunQuestion(Some((points, 0.1 / 100.0))));
        w.insert_resource(ViewPoints(-1));
        for _ in 0..400 {
            app.update();
        }
        app.world().resource::<ViewPoints>().0
    }
}
