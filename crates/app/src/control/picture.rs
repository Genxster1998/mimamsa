//! Draws the app without a window, for pictures.

use std::sync::Arc;

use egui::{ClippedPrimitive, ColorImage, TexturesDelta};
use egui_wgpu::{RenderState, RendererOptions, ScreenDescriptor, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew, wgpu};

pub struct Camera {
    gpu: RenderState,
}

impl Camera {
    pub fn new() -> Result<Self, String> {
        let setup = WgpuSetup::CreateNew(WgpuSetupCreateNew::without_display_handle());
        let instance = pollster::block_on(setup.new_instance());
        let config = WgpuConfiguration { wgpu_setup: setup, ..Default::default() };
        let gpu = pollster::block_on(RenderState::create(&config, &instance, None, RendererOptions::PREDICTABLE)).map_err(|e| format!("No graphics to draw a picture with: {e}"))?;
        Ok(Self { gpu })
    }

    /// Takes in the images (letters, mostly) that the next pictures need.
    pub fn textures(&mut self, mut delta: TexturesDelta) {
        let mut renderer = self.gpu.renderer.write();
        for (id, images) in delta.set.drain() {
            for image in images {
                renderer.update_texture(&self.gpu.device, &self.gpu.queue, id, &image);
            }
        }
        for id in delta.free.drain() {
            renderer.free_texture(&id);
        }
    }

    pub fn take(&mut self, shapes: &[ClippedPrimitive], size: [u32; 2], pixels_per_point: f32) -> Result<Arc<ColorImage>, String> {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let mut renderer = self.gpu.renderer.write();
        let screen = ScreenDescriptor { size_in_pixels: size, pixels_per_point };
        let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.gpu.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut buffers = renderer.update_buffers(device, queue, &mut encoder, shapes, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("picture"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                        depth_slice: None,
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            renderer.render(&mut pass, shapes, &screen);
        }
        // Rows are copied out at a width the graphics card likes.
        let row = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let copy = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture"),
            size: u64::from(row) * u64::from(size[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &copy, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            extent,
        );
        buffers.push(encoder.finish());
        queue.submit(buffers);
        let (done, ready) = std::sync::mpsc::channel();
        copy.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = done.send(r);
        });
        device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("The picture wasn't drawn: {e}"))?;
        ready.recv().map_err(|e| e.to_string())?.map_err(|e| format!("The picture can't be read back: {e}"))?;
        let bgra = matches!(self.gpu.target_format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let data = copy.slice(..).get_mapped_range().map_err(|e| format!("The picture can't be read back: {e}"))?;
        let mut rgb = Vec::with_capacity((size[0] * size[1] * 4) as usize);
        for line in data.chunks_exact(row as usize) {
            for px in line[..(size[0] * 4) as usize].as_chunks::<4>().0 {
                rgb.extend(if bgra { [px[2], px[1], px[0], 255] } else { [px[0], px[1], px[2], 255] });
            }
        }
        Ok(Arc::new(ColorImage::from_rgba_unmultiplied([size[0] as usize, size[1] as usize], &rgb)))
    }
}
