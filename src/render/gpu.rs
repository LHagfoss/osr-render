//! Pipeline, bind group and texture setup for the renderer.

use wgpu::util::DeviceExt;

use super::{ACCUM_FORMAT, DEPTH_FORMAT, FORMAT};
use crate::sim::Sprite;

pub struct Inputs<'a> {
    pub width: u32,
    pub height: u32,
    pub atlas: (u32, u32, &'a [u8]),
    pub background: Option<&'a image::RgbaImage>,
    /// Premultiplied skin texture atlas.
    pub skin: Option<&'a image::RgbaImage>,
    /// Premultiplied result-card layers.
    pub overlay: Option<&'a image::RgbaImage>,
    pub layer: &'a wgpu::TextureView,
    pub target: &'a wgpu::TextureView,
    pub accum: Option<&'a wgpu::TextureView>,
    pub blur_samples: u32,
}

pub struct Pipelines {
    pub sprites: wgpu::RenderPipeline,
    pub body: wgpu::RenderPipeline,
    pub accum: wgpu::RenderPipeline,
    pub resolve: wgpu::RenderPipeline,
    pub main_bg: wgpu::BindGroup,
    pub body_bg: wgpu::BindGroup,
    pub accum_bg: wgpu::BindGroup,
    pub resolve_bg: Option<wgpu::BindGroup>,
}

pub fn instance_buffer(device: &wgpu::Device, cap: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("instances"),
        size: (cap * std::mem::size_of::<Sprite>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_entry(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    (w, h): (u32, u32),
    format: wgpu::TextureFormat,
    data: &[u8],
) -> wgpu::TextureView {
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            data,
        )
        .create_view(&Default::default())
}

fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: &[wgpu::BindingResource<'_>],
) -> wgpu::BindGroup {
    let entries: Vec<_> = resources
        .iter()
        .enumerate()
        .map(|(i, r)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: r.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

impl Pipelines {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, i: Inputs<'_>) -> Self {
        use wgpu::ShaderStages as S;
        let sprite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprites"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(include_str!("post.wgsl").into()),
        });

        let globals = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("globals"),
            contents: bytemuck::cast_slice(&[i.width as f32, i.height as f32, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let (aw, ah, apx) = i.atlas;
        let atlas = upload(
            device,
            queue,
            "glyph atlas",
            (aw, ah),
            wgpu::TextureFormat::R8Unorm,
            apx,
        );
        let background = match i.background {
            Some(img) => upload(
                device,
                queue,
                "background",
                img.dimensions(),
                FORMAT,
                img.as_raw(),
            ),
            None => upload(device, queue, "background", (1, 1), FORMAT, &[0, 0, 0, 255]),
        };
        let skin = match i.skin {
            Some(img) => upload(
                device,
                queue,
                "skin atlas",
                img.dimensions(),
                FORMAT,
                img.as_raw(),
            ),
            None => upload(device, queue, "skin atlas", (1, 1), FORMAT, &[0, 0, 0, 0]),
        };
        let overlay = match i.overlay {
            Some(img) => upload(
                device,
                queue,
                "result card",
                img.dimensions(),
                FORMAT,
                img.as_raw(),
            ),
            None => upload(device, queue, "result card", (1, 1), FORMAT, &[0, 0, 0, 0]),
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let main_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("main"),
            entries: &[
                uniform_entry(0, S::VERTEX_FRAGMENT),
                texture_entry(1, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: S::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(3, false),
                texture_entry(4, true),
                texture_entry(5, true),
                texture_entry(6, true),
            ],
        });
        let main_bg = bind(
            device,
            &main_layout,
            &[
                globals.as_entire_binding(),
                wgpu::BindingResource::TextureView(&atlas),
                wgpu::BindingResource::Sampler(&sampler),
                wgpu::BindingResource::TextureView(i.layer),
                wgpu::BindingResource::TextureView(&background),
                wgpu::BindingResource::TextureView(&skin),
                wgpu::BindingResource::TextureView(&overlay),
            ],
        );
        let body_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("body"),
            entries: &[uniform_entry(0, S::VERTEX_FRAGMENT)],
        });
        let body_bg = bind(device, &body_layout, &[globals.as_entire_binding()]);

        let weight = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("blur weight"),
            contents: bytemuck::cast_slice(&[1.0 / i.blur_samples as f32, 0.0, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[texture_entry(0, false), uniform_entry(1, S::FRAGMENT)],
        });
        let accum_bg = bind(
            device,
            &post_layout,
            &[
                wgpu::BindingResource::TextureView(i.target),
                weight.as_entire_binding(),
            ],
        );
        let resolve_bg = i.accum.map(|accum| {
            bind(
                device,
                &post_layout,
                &[
                    wgpu::BindingResource::TextureView(accum),
                    weight.as_entire_binding(),
                ],
            )
        });

        let attrs = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Uint32,
            5 => Float32
        ];
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Sprite>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attrs,
        };
        let strip = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        };

        let pipeline = |label: &str,
                        layout: &wgpu::BindGroupLayout,
                        module: &wgpu::ShaderModule,
                        vs: &str,
                        fs: &str,
                        format: wgpu::TextureFormat,
                        blend: Option<wgpu::BlendState>,
                        instanced: bool,
                        depth: bool| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            let buffers = [Some(instance_layout.clone())];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: if instanced { &buffers } else { &[] },
                },
                primitive: if instanced { strip } else { Default::default() },
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        Self {
            sprites: pipeline(
                "sprites",
                &main_layout,
                &sprite_shader,
                "vs",
                "fs",
                FORMAT,
                Some(wgpu::BlendState::ALPHA_BLENDING),
                true,
                false,
            ),
            body: pipeline(
                "slider body",
                &body_layout,
                &sprite_shader,
                "vs",
                "fs_body",
                FORMAT,
                None,
                true,
                true,
            ),
            accum: pipeline(
                "accumulate",
                &post_layout,
                &post_shader,
                "vs_full",
                "fs_accum",
                ACCUM_FORMAT,
                Some(additive),
                false,
                false,
            ),
            resolve: pipeline(
                "resolve",
                &post_layout,
                &post_shader,
                "vs_full",
                "fs_resolve",
                FORMAT,
                None,
                false,
                false,
            ),
            main_bg,
            body_bg,
            accum_bg,
            resolve_bg,
        }
    }
}
