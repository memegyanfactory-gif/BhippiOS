//! G0.1 / G0.2: what does it cost to render a frame offscreen with wgpu,
//! read it back and copy it into a shared-memory ring (what the Game pane
//! will paint), at 720p and 1080p, on the real GPU and on the software
//! fallback (WARP)? The GPU work is kept light (a clear plus a full-screen
//! triangle) so the numbers measure the transport, not the scene.

use std::time::Instant;

const FRAMES: usize = 120;
const SHADER: &str = r#"
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(i) - 1);
    let y = f32(i32(i & 1u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}
@fragment
fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(fract(p.x / 64.0), fract(p.y / 64.0), 0.5, 1.0);
}
"#;

fn main() {
    for fallback in [false, true] {
        for (w, h) in [(1280u32, 720u32), (1920, 1080)] {
            match run(w, h, fallback) {
                Ok(line) => println!("{line}"),
                Err(e) => println!("{}x{} fallback={fallback}: {e}", w, h),
            }
        }
    }
}

fn run(width: u32, height: u32, fallback: bool) -> Result<String, String> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: fallback,
        compatible_surface: None,
        ..Default::default()
    }))
    .map_err(|e| format!("no adapter: {e}"))?;
    let name = adapter.get_info().name;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map_err(|e| format!("no device: {e}"))?;

    let format = wgpu::TextureFormat::Bgra8Unorm;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&Default::default());
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            targets: &[Some(format.into())],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let size = u64::from(row) * u64::from(height);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let ring = SharedRing::new((width * height * 4) as usize)?;

    let (mut render_ms, mut read_ms, mut copy_ms) = (0f64, 0f64, 0f64);
    for frame in 0..FRAMES + 10 {
        let t0 = Instant::now();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        let t1 = Instant::now();
        let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
        let t2 = Instant::now();
        ring.write(&data, (width * 4) as usize, row as usize, height as usize);
        let t3 = Instant::now();
        drop(data);
        readback.unmap();
        if frame >= 10 {
            render_ms += (t1 - t0).as_secs_f64() * 1000.;
            read_ms += (t2 - t1).as_secs_f64() * 1000.;
            copy_ms += (t3 - t2).as_secs_f64() * 1000.;
        }
    }
    let n = FRAMES as f64;
    let total = (render_ms + read_ms + copy_ms) / n;
    Ok(format!(
        "{width}x{height} on {name} (fallback={fallback}): render+readback {:.2} ms, map {:.3} ms, copy to shared memory {:.2} ms; total {total:.2} ms/frame ({:.0} fps max)",
        render_ms / n,
        read_ms / n,
        copy_ms / n,
        1000. / total
    ))
}

/// One frame slot in a shared-memory mapping (the real ring has several).
struct SharedRing {
    base: *mut u8,
    len: usize,
}

impl SharedRing {
    fn new(len: usize) -> Result<Self, String> {
        use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows::Win32::System::Memory::{
            CreateFileMappingW, FILE_MAP_ALL_ACCESS, MapViewOfFile, PAGE_READWRITE,
        };
        // SAFETY: an anonymous mapping owned by this process for its lifetime.
        unsafe {
            let mapping = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                (len >> 32) as u32,
                len as u32,
                windows::core::PCWSTR::null(),
            )
            .map_err(|e| e.to_string())?;
            let view = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, len);
            if view.Value.is_null() {
                return Err("MapViewOfFile failed".into());
            }
            Ok(Self { base: view.Value.cast(), len })
        }
    }

    /// Copies a padded frame (rows of `stride` bytes) as tight rows.
    fn write(&self, src: &[u8], tight: usize, stride: usize, rows: usize) {
        // SAFETY: `base` points at `len` mapped bytes; rows are bounded by it.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.base, self.len) };
        for r in 0..rows {
            dst[r * tight..(r + 1) * tight].copy_from_slice(&src[r * stride..r * stride + tight]);
        }
    }
}
