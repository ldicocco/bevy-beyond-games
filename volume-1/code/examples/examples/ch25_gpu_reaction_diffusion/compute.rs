//! Render-world half of `ch25_gpu_reaction_diffusion`: the compute pipelines,
//! their bind groups and the compute pass that advances the simulation.

use std::sync::atomic::Ordering;

use bevy::{
    core_pipeline::schedule::camera_driver,
    ecs::system::SystemParam,
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        extract_resource::ExtractResourcePlugin,
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{texture_storage_2d, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, RenderGraph, RenderQueue},
        texture::GpuImage,
    },
    shader::ShaderDefVal,
};

// Child modules may use the private items of their parent module.
use crate::{
    GRID, SHADER_PATH, SimulationControl, SimulationImages, SimulationParams,
    StepCounter, WORKGROUP_SIZE,
};

// ANCHOR: plugin
pub struct GrayScottComputePlugin;

impl Plugin for GrayScottComputePlugin {
    fn build(&self, app: &mut App) {
        let steps = StepCounter::default();
        app.insert_resource(steps.clone()).add_plugins((
            ExtractResourcePlugin::<SimulationImages>::default(),
            ExtractResourcePlugin::<SimulationParams>::default(),
            ExtractResourcePlugin::<SimulationControl>::default(),
        ));

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return; // no renderer (for example in a headless test)
        };
        render_app
            .insert_resource(steps)
            .init_resource::<SimulationState>()
            // Once per GPU device: create the pipelines.
            .add_systems(RenderStartup, init_pipelines)
            // Every frame, after textures are uploaded: (re)build bind groups.
            .add_systems(
                Render,
                prepare_bind_groups.in_set(RenderSystems::PrepareBindGroups),
            )
            // Every frame, while the GPU commands are recorded: our compute
            // pass, before the cameras draw (and sample the display texture).
            .add_systems(RenderGraph, run_simulation.before(camera_driver));
    }
}
// ANCHOR_END: plugin

#[derive(Resource)]
struct SimulationPipelines {
    layout: BindGroupLayoutDescriptor,
    init: CachedComputePipelineId,
    simulate: CachedComputePipelineId,
    colorize: CachedComputePipelineId,
}

// ANCHOR: init_pipelines
fn init_pipelines(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    // The shape of bind group 0, in the order of the @binding numbers.
    let layout = BindGroupLayoutDescriptor::new(
        "gray_scott_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                texture_storage_2d(
                    TextureFormat::Rgba32Float,
                    StorageTextureAccess::ReadOnly,
                ),
                texture_storage_2d(
                    TextureFormat::Rgba32Float,
                    StorageTextureAccess::WriteOnly,
                ),
                uniform_buffer::<SimulationParams>(false),
                texture_storage_2d(
                    TextureFormat::Rgba16Float,
                    StorageTextureAccess::WriteOnly,
                ),
            ),
        ),
    );
    let shader = asset_server.load(SHADER_PATH);
    // One pipeline per entry point. The shader def becomes the WESL constant
    // `constants::WORKGROUP_SIZE`, so Rust and WESL cannot disagree on it.
    let queue = |entry_point: &'static str| {
        pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(format!("gray_scott_{entry_point}").into()),
            layout: vec![layout.clone()],
            shader: shader.clone(),
            shader_defs: vec![ShaderDefVal::UInt(
                "WORKGROUP_SIZE".into(),
                WORKGROUP_SIZE,
            )],
            entry_point: Some(entry_point.into()),
            ..default()
        })
    };
    let pipelines = SimulationPipelines {
        init: queue("init"),
        simulate: queue("simulate"),
        colorize: queue("colorize"),
        layout,
    };
    commands.insert_resource(pipelines);
}
// ANCHOR_END: init_pipelines

/// Two bind groups for ping-pong: [A -> B] and [B -> A].
#[derive(Resource)]
struct SimulationBindGroups([BindGroup; 2]);

/// Our pipelines and the cache that compiles them: both systems below need the pair.
#[derive(SystemParam)]
struct CachedPipelines<'w> {
    pipelines: Res<'w, SimulationPipelines>,
    pipeline_cache: Res<'w, PipelineCache>,
}

// ANCHOR: prepare_bind_groups
fn prepare_bind_groups(
    mut commands: Commands,
    cached: CachedPipelines,
    gpu_images: Res<RenderAssets<GpuImage>>,
    images: Res<SimulationImages>,
    params: Res<SimulationParams>,
    render_device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let CachedPipelines {
        pipelines,
        pipeline_cache,
    } = cached;
    let (Some(a), Some(b), Some(display)) = (
        gpu_images.get(&images.state_a),
        gpu_images.get(&images.state_b),
        gpu_images.get(&images.display),
    ) else {
        return; // textures not uploaded yet
    };
    // Copy the extracted parameters into a GPU uniform buffer.
    let mut uniform = UniformBuffer::from(params.clone());
    uniform.write_buffer(&render_device, &queue);

    let layout = pipeline_cache.get_bind_group_layout(&pipelines.layout);
    let bind_group = |input: &GpuImage, output: &GpuImage| {
        render_device.create_bind_group(
            "gray_scott_bind_group",
            &layout,
            &BindGroupEntries::sequential((
                &input.texture_view,
                &output.texture_view,
                &uniform,
                &display.texture_view,
            )),
        )
    };
    commands
        .insert_resource(SimulationBindGroups([bind_group(a, b), bind_group(b, a)]));
}
// ANCHOR_END: prepare_bind_groups

/// Remembers which seed the textures were initialized with.
#[derive(Resource, Default)]
struct SimulationState {
    initialized_seed: Option<u32>,
}

// ANCHOR: run_simulation
fn run_simulation(
    mut render_context: RenderContext,
    cached: CachedPipelines,
    bind_groups: Option<Res<SimulationBindGroups>>,
    params: Res<SimulationParams>,
    control: Res<SimulationControl>,
    steps: Res<StepCounter>,
    mut state: ResMut<SimulationState>,
) {
    let CachedPipelines {
        pipelines,
        pipeline_cache,
    } = cached;
    let Some(bind_groups) = bind_groups else {
        return;
    };
    // Pipelines compile in the background; skip frames until all are ready.
    let (Some(init), Some(simulate), Some(colorize)) = (
        pipeline_cache.get_compute_pipeline(pipelines.init),
        pipeline_cache.get_compute_pipeline(pipelines.simulate),
        pipeline_cache.get_compute_pipeline(pipelines.colorize),
    ) else {
        return;
    };
    // Enough 8x8 workgroups to cover the grid (the shader ignores the excess).
    let groups = (GRID + WORKGROUP_SIZE - 1) / WORKGROUP_SIZE;

    let mut pass =
        render_context
            .command_encoder()
            .begin_compute_pass(&ComputePassDescriptor {
                label: Some("gray_scott"),
                ..default()
            });

    if state.initialized_seed != Some(params.seed) {
        // Bind group 1 writes into texture A.
        pass.set_pipeline(init);
        pass.set_bind_group(0, &bind_groups.0[1], &[]);
        pass.dispatch_workgroups(groups.x, groups.y, 1);
        state.initialized_seed = Some(params.seed);
        steps.0.store(0, Ordering::Relaxed);
    }

    // Ping-pong: A -> B, B -> A, ... Each dispatch sees the previous one's output.
    pass.set_pipeline(simulate);
    for step in 0..control.steps_per_frame {
        pass.set_bind_group(0, &bind_groups.0[(step % 2) as usize], &[]);
        pass.dispatch_workgroups(groups.x, groups.y, 1);
    }
    steps
        .0
        .fetch_add(control.steps_per_frame, Ordering::Relaxed);

    // After an even number of steps the newest state is in A (input of group 0).
    pass.set_pipeline(colorize);
    pass.set_bind_group(0, &bind_groups.0[0], &[]);
    pass.dispatch_workgroups(groups.x, groups.y, 1);
}
// ANCHOR_END: run_simulation
