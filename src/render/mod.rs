//! Headless wgpu renderer.
//!
//! Per output frame: for each motion-blur sub-frame, run the draw ops into `target`
//! (slider bodies go through `layer` first), optionally accumulate into a float
//! texture, then copy the result into a ring of staging buffers so the GPU never
//! waits on the CPU. With `nv12` the finished frame is converted to NV12 on the
//! GPU first (`nv12.rs`), so readback and the ffmpeg pipe carry 1.5 bytes a
//! pixel and ffmpeg does no colour conversion.

mod atlas;
mod gpu;
mod nv12;

pub use nv12::Post;

use std::collections::VecDeque;
use std::sync::mpsc;

use anyhow::{Context, Result};

use crate::sim::{DrawList, DrawOp, Sprite};
use gpu::Pipelines;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const ACCUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const CLEAR: wgpu::Color = wgpu::Color {
    r: 0.035,
    g: 0.035,
    b: 0.045,
    a: 1.0,
};
/// Frames in flight between submit and readback.
const RING: usize = 3;

type MapResult = Result<(), wgpu::BufferAsyncError>;

struct Pending {
    slot: usize,
    index: Option<wgpu::SubmissionIndex>,
    rx: mpsc::Receiver<MapResult>,
}

pub struct Options {
    pub width: u32,
    pub height: u32,
    /// Sub-frames averaged per output frame (1 = no motion blur).
    pub blur_samples: u32,
    pub background: Option<image::RgbaImage>,
    pub skin_atlas: Option<image::RgbaImage>,
    /// Premultiplied result-card layers (`thumbnail::card`).
    pub overlay: Option<image::RgbaImage>,
    /// Hand out NV12 frames instead of RGBA when the size allows it.
    pub nv12: bool,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    p: Pipelines,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    layer_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    accum_view: Option<wgpu::TextureView>,
    output: Option<(wgpu::Texture, wgpu::TextureView)>,
    instances: wgpu::Buffer,
    instance_cap: usize,
    staging: Vec<wgpu::Buffer>,
    next_slot: usize,
    in_flight: VecDeque<Pending>,
    padded_row: u32,
    nv12: Option<nv12::Nv12>,
    pub width: u32,
    pub height: u32,
    pub blur_samples: u32,
    pub adapter_info: String,
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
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
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

impl Renderer {
    pub fn new(opts: Options) -> Result<Self> {
        let Options {
            width,
            height,
            blur_samples,
            background,
            skin_atlas,
            overlay,
            nv12: want_nv12,
        } = opts;
        let blur_samples = blur_samples.max(1);
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else if cfg!(target_os = "windows") {
            wgpu::Backends::DX12 | wgpu::Backends::VULKAN
        } else {
            wgpu::Backends::VULKAN
        };
        let instance = wgpu::Instance::new(desc);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("no compatible GPU adapter found")?;
        let info = adapter.get_info();
        let adapter_info = format!("{} ({:?})", info.name, info.backend);
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("osr-render"),
                ..Default::default()
            }))?;

        use wgpu::TextureUsages as U;
        let target = texture(
            &device,
            "target",
            width,
            height,
            FORMAT,
            U::RENDER_ATTACHMENT | U::COPY_SRC | U::TEXTURE_BINDING,
        );
        let target_view = target.create_view(&Default::default());
        let layer = texture(
            &device,
            "slider layer",
            width,
            height,
            FORMAT,
            U::RENDER_ATTACHMENT | U::TEXTURE_BINDING,
        );
        let layer_view = layer.create_view(&Default::default());
        let depth = texture(
            &device,
            "slider depth",
            width,
            height,
            DEPTH_FORMAT,
            U::RENDER_ATTACHMENT,
        );
        let depth_view = depth.create_view(&Default::default());
        let (accum_view, output) = if blur_samples > 1 {
            let accum = texture(
                &device,
                "accum",
                width,
                height,
                ACCUM_FORMAT,
                U::RENDER_ATTACHMENT | U::TEXTURE_BINDING,
            );
            let out = texture(
                &device,
                "output",
                width,
                height,
                FORMAT,
                U::RENDER_ATTACHMENT | U::COPY_SRC | U::TEXTURE_BINDING,
            );
            let out_view = out.create_view(&Default::default());
            (
                Some(accum.create_view(&Default::default())),
                Some((out, out_view)),
            )
        } else {
            (None, None)
        };

        let (aw, ah, apx) = atlas::build()?;
        let p = Pipelines::new(
            &device,
            &queue,
            gpu::Inputs {
                width,
                height,
                atlas: (aw, ah, &apx),
                background: background.as_ref(),
                skin: skin_atlas.as_ref(),
                overlay: overlay.as_ref(),
                layer: &layer_view,
                target: &target_view,
                accum: accum_view.as_ref(),
                blur_samples,
            },
        );

        let nv12 = (want_nv12 && nv12::supported(width, height)).then(|| {
            let source = output.as_ref().map_or(&target_view, |(_, v)| v);
            nv12::Nv12::new(&device, source, width, height)
        });
        let padded_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let frame_size = if nv12.is_some() {
            nv12::frame_bytes(width, height)
        } else {
            padded_row as u64 * height as u64
        };
        let staging = (0..RING)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("readback"),
                    size: frame_size,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })
            .collect();
        let instance_cap = 8192;
        let instances = gpu::instance_buffer(&device, instance_cap);
        Ok(Self {
            device,
            queue,
            p,
            target,
            target_view,
            layer_view,
            depth_view,
            accum_view,
            output,
            instances,
            instance_cap,
            staging,
            next_slot: 0,
            in_flight: VecDeque::new(),
            padded_row,
            nv12,
            width,
            height,
            blur_samples,
            adapter_info,
        })
    }

    /// Whether frames come out as NV12 (else tightly packed RGBA8).
    pub fn is_nv12(&self) -> bool {
        self.nv12.is_some()
    }

    /// Render one frame and wait for its pixels (tightly packed RGBA8).
    pub fn render(&mut self, subframes: &[DrawList]) -> Result<Vec<u8>> {
        let mut done = self.submit(subframes, Post::NONE)?;
        done.extend(self.finish()?);
        done.pop().context("no frame produced")
    }

    /// Queue one output frame made of `blur_samples` sub-frames. Returns frames whose
    /// readback had to complete to free a slot, oldest first. `post` is applied
    /// on the GPU in NV12 mode; RGBA callers apply it themselves.
    pub fn submit(&mut self, subframes: &[DrawList], post: Post) -> Result<Vec<Vec<u8>>> {
        let mut done = Vec::new();
        if self.in_flight.len() >= RING {
            done.push(self.collect_oldest()?);
        }
        let total: usize = subframes.iter().map(|d| d.sprites.len()).sum();
        if total > self.instance_cap {
            self.instance_cap = total.next_power_of_two();
            self.instances = gpu::instance_buffer(&self.device, self.instance_cap);
        }
        let mut all: Vec<Sprite> = Vec::with_capacity(total);
        let mut bases = Vec::with_capacity(subframes.len());
        for d in subframes {
            bases.push(all.len() as u32);
            all.extend_from_slice(&d.sprites);
        }
        if !all.is_empty() {
            self.queue
                .write_buffer(&self.instances, 0, bytemuck::cast_slice(&all));
        }

        let mut enc = self.device.create_command_encoder(&Default::default());
        let blur = self.accum_view.is_some();
        for (k, (d, &base)) in subframes.iter().zip(&bases).enumerate() {
            self.encode_subframe(&mut enc, d, base);
            if let Some(accum) = &self.accum_view {
                let load = if k == 0 {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                } else {
                    wgpu::LoadOp::Load
                };
                let mut pass = begin(&mut enc, accum, load, None);
                pass.set_pipeline(&self.p.accum);
                pass.set_bind_group(0, &self.p.accum_bg, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        let source = if blur {
            let (_, out_view) = self.output.as_ref().unwrap();
            let mut pass = begin(&mut enc, out_view, wgpu::LoadOp::Clear(CLEAR), None);
            pass.set_pipeline(&self.p.resolve);
            pass.set_bind_group(0, self.p.resolve_bg.as_ref().unwrap(), &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            &self.output.as_ref().unwrap().0
        } else {
            &self.target
        };

        let slot = self.next_slot;
        self.next_slot = (slot + 1) % RING;
        if let Some(n) = &self.nv12 {
            n.encode(&self.queue, &mut enc, post);
            enc.copy_buffer_to_buffer(&n.out, 0, &self.staging[slot], 0, None);
        } else {
            self.copy_rgba(&mut enc, source, slot);
        }
        let index = self.queue.submit([enc.finish()]);
        let (tx, rx) = mpsc::channel();
        self.staging[slot]
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
        self.in_flight.push_back(Pending { slot, index, rx });
        Ok(done)
    }

    fn copy_rgba(&self, enc: &mut wgpu::CommandEncoder, source: &wgpu::Texture, slot: usize) {
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: source,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.staging[slot],
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }

    fn encode_subframe(&self, enc: &mut wgpu::CommandEncoder, d: &DrawList, base: u32) {
        let mut load = wgpu::LoadOp::Clear(CLEAR);
        if d.ops.is_empty() {
            begin(enc, &self.target_view, load, None);
            return;
        }
        for op in &d.ops {
            match *op {
                DrawOp::Sprites { start, end } => {
                    let mut pass = begin(enc, &self.target_view, load, None);
                    pass.set_pipeline(&self.p.sprites);
                    pass.set_bind_group(0, &self.p.main_bg, &[]);
                    pass.set_vertex_buffer(0, self.instances.slice(..));
                    pass.draw(0..4, base + start..base + end);
                }
                DrawOp::Slider {
                    start,
                    end,
                    composite,
                } => {
                    {
                        let mut pass = begin(
                            enc,
                            &self.layer_view,
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            Some(&self.depth_view),
                        );
                        pass.set_pipeline(&self.p.body);
                        pass.set_bind_group(0, &self.p.body_bg, &[]);
                        pass.set_vertex_buffer(0, self.instances.slice(..));
                        pass.draw(0..4, base + start..base + end);
                    }
                    let mut pass = begin(enc, &self.target_view, load, None);
                    pass.set_pipeline(&self.p.sprites);
                    pass.set_bind_group(0, &self.p.main_bg, &[]);
                    pass.set_vertex_buffer(0, self.instances.slice(..));
                    pass.draw(0..4, base + composite..base + composite + 1);
                }
            }
            load = wgpu::LoadOp::Load;
        }
    }

    /// Drain every frame still in flight, oldest first.
    pub fn finish(&mut self) -> Result<Vec<Vec<u8>>> {
        let mut done = Vec::new();
        while !self.in_flight.is_empty() {
            done.push(self.collect_oldest()?);
        }
        Ok(done)
    }

    fn collect_oldest(&mut self) -> Result<Vec<u8>> {
        let p = self.in_flight.pop_front().context("nothing in flight")?;
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: p.index,
                timeout: None,
            })
            .context("GPU poll")?;
        p.rx.recv()?.context("mapping readback buffer")?;
        let buf = &self.staging[p.slot];
        if self.nv12.is_some() {
            let out = buf
                .slice(..)
                .get_mapped_range()
                .context("reading mapped buffer")?
                .to_vec();
            buf.unmap();
            return Ok(out);
        }
        let row = (self.width * 4) as usize;
        let mut out = Vec::with_capacity(row * self.height as usize);
        {
            let data = buf
                .slice(..)
                .get_mapped_range()
                .context("reading mapped buffer")?;
            if self.padded_row as usize == row {
                out.extend_from_slice(&data[..row * self.height as usize]);
            } else {
                for y in 0..self.height as usize {
                    let start = y * self.padded_row as usize;
                    out.extend_from_slice(&data[start..start + row]);
                }
            }
        }
        buf.unmap();
        Ok(out)
    }
}

fn begin<'a>(
    enc: &'a mut wgpu::CommandEncoder,
    view: &'a wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    depth: Option<&'a wgpu::TextureView>,
) -> wgpu::RenderPass<'a> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn renderer(nv12: bool) -> Renderer {
        Renderer::new(Options {
            width: 8,
            height: 4,
            blur_samples: 1,
            background: None,
            skin_atlas: None,
            overlay: None,
            nv12,
        })
        .expect("GPU")
    }

    fn frame(r: &mut Renderer, post: Post) -> Vec<u8> {
        let mut done = r.submit(&[DrawList::default()], post).unwrap();
        done.extend(r.finish().unwrap());
        done.pop().unwrap()
    }

    /// BT.709 limited range, as ffmpeg converted our RGBA before.
    fn yuv([r, g, b]: [f32; 3]) -> [u8; 3] {
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        [
            (16.0 + 219.0 * l).round() as u8,
            (128.0 + 224.0 * (b - l) / 1.8556).round() as u8,
            (128.0 + 224.0 * (r - l) / 1.5748).round() as u8,
        ]
    }

    /// Needs a GPU (CI has none): `cargo test -- --ignored nv12`.
    #[test]
    #[ignore]
    fn nv12_matches_the_rgba_frame_and_applies_post() {
        let rgba = renderer(false).render(&[DrawList::default()]).unwrap();
        let px = [0, 1, 2].map(|c| rgba[c] as f32 / 255.0);
        let [y, u, v] = yuv(px);
        let mut r = renderer(true);
        assert!(r.is_nv12());
        let f = frame(&mut r, Post::NONE);
        assert_eq!(f.len(), 8 * 4 * 3 / 2);
        assert!(f[..32].iter().all(|&b| b == y), "{:?} vs {y}", &f[..32]);
        assert!(f[32..].chunks(2).all(|c| c == [u, v]), "{:?}", &f[32..]);
        let white = frame(
            &mut r,
            Post {
                flash: 1.0,
                ..Post::NONE
            },
        );
        assert_eq!((white[0], white[32], white[33]), (235, 128, 128));
        let black = frame(
            &mut r,
            Post {
                black: 1.0,
                ..Post::NONE
            },
        );
        assert_eq!((black[0], black[32], black[33]), (16, 128, 128));
    }

    #[test]
    fn nv12_needs_even_sizes() {
        assert!(nv12::supported(1080, 1920) && nv12::supported(1920, 1080));
        assert!(!nv12::supported(1078, 1920) && !nv12::supported(1080, 1081));
    }
}
