//! GPU conversion of the finished frame to NV12, the encoder's native input:
//! 1.5 bytes a pixel instead of RGBA's 4, and no colour conversion in ffmpeg.

use bytemuck::{Pod, Zeroable};

/// A change to the whole finished frame (the `[edit]` transitions).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Post {
    /// Scale about the centre (1 = unchanged).
    pub zoom: f32,
    /// Mix toward white (0..1).
    pub flash: f32,
    /// Mix toward black (0..1).
    pub black: f32,
}

impl Post {
    pub const NONE: Post = Post {
        zoom: 1.0,
        flash: 0.0,
        black: 0.0,
    };
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    width: u32,
    height: u32,
    zoom: f32,
    flash: f32,
    black: f32,
    _pad: [f32; 3],
}

/// NV12 needs even sizes; the shader packs 4 pixels per word.
pub fn supported(width: u32, height: u32) -> bool {
    width.is_multiple_of(4) && height.is_multiple_of(2) && width > 0 && height > 0
}

pub fn frame_bytes(width: u32, height: u32) -> u64 {
    width as u64 * height as u64 * 3 / 2
}

pub struct Nv12 {
    pipeline: wgpu::ComputePipeline,
    bind: wgpu::BindGroup,
    params: wgpu::Buffer,
    pub out: wgpu::Buffer,
    width: u32,
    height: u32,
}

impl Nv12 {
    pub fn new(device: &wgpu::Device, source: &wgpu::TextureView, width: u32, height: u32) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nv12"),
            source: wgpu::ShaderSource::Wgsl(include_str!("nv12.wgsl").into()),
        });
        use wgpu::ShaderStages as S;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nv12"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nv12"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("nv12"),
            layout: Some(&pl),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        // Clamp to edge like the CPU zoom, which clamps its sample positions.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let out = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nv12 out"),
            size: frame_bytes(width, height),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nv12 params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nv12"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: out.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params.as_entire_binding(),
                },
            ],
        });
        Self {
            pipeline,
            bind,
            params,
            out,
            width,
            height,
        }
    }

    /// Convert the source into `out` (call before the readback copy). The
    /// params write lands before this frame's submit, after the previous one.
    pub fn encode(&self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, post: Post) {
        let params = Params {
            width: self.width,
            height: self.height,
            zoom: post.zoom,
            flash: post.flash,
            black: post.black,
            _pad: [0.0; 3],
        };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("nv12"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.dispatch_workgroups(
            (self.width / 4).div_ceil(16),
            (self.height / 2).div_ceil(8),
            1,
        );
    }
}
