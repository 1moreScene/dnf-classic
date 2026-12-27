//! 复用移动端末级着色器，以原生尺寸的离屏颜色附件替代窗口交换链。
use super::*;

impl ProfileDevice {
    /// 渲染真正的呈现帧。逻辑画布回读不经过双线性采样，也不含物理分辨率叠层。
    pub(crate) fn read_mobile(
        &mut self,
        canvas: &Canvas,
        width: u32,
        height: u32,
    ) -> Result<Canvas> {
        let r = match &mut self.0 {
            TestDevice::Wgpu(r) => r,
            #[cfg(windows)]
            TestDevice::Dx11(_) => anyhow::bail!("移动端呈现测试需要 wgpu"),
        };
        let device = &r.device;
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let module = device.create_shader_module(wgpu::include_wgsl!("../present.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Mobile present test"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let rect = canvas
            .viewport(width as usize, height as usize)
            .unwrap()
            .map(|v| v as u32);
        let params = [
            rect,
            [
                canvas.width as u32,
                canvas.height as u32,
                format.is_srgb() as u32,
                1,
            ],
        ];
        let view = buffer(device, 32, Usage::UNIFORM | Usage::COPY_DST);
        r.queue
            .write_buffer(&view, 0, bytemuck::cast_slice(&params));
        // 即使本帧没有高清文字和按键，也为每个 32×32 块提供空索引，避免着色器越界读取。
        let table_bytes = u64::from(rect[2].div_ceil(32)) * u64::from(rect[3].div_ceil(32)) * 4;
        let bytes = bytemuck::cast_slice(canvas.text_pixels());
        let letters = buffer(
            device,
            table_bytes.max(bytes.len() as u64),
            Usage::STORAGE | Usage::COPY_DST,
        );
        if !bytes.is_empty() {
            r.queue.write_buffer(&letters, 0, bytes);
        }
        let group = bindings(
            device,
            pipeline.get_bind_group_layout(0),
            &[&r.pixels, &view, &letters],
        );
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Mobile physical pixels"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let pitch = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let dst = buffer(
            device,
            u64::from(pitch) * u64::from(height),
            Usage::COPY_DST | Usage::MAP_READ,
        );
        let mut encoder = r.encoder();
        {
            let attachment = target.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &attachment,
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
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &dst,
                layout: wgpu::TexelCopyBufferLayout {
                    bytes_per_row: Some(pitch),
                    ..Default::default()
                },
            },
            target.size(),
        );
        r.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        dst.map_async(wgpu::MapMode::Read, .., move |status| {
            let _ = tx.send(status);
        });
        r.device.poll(wgpu::PollType::wait_indefinitely())?;
        rx.recv()??;
        let mut result = Canvas::new(width as usize, height as usize)?;
        {
            let data = dst.get_mapped_range(..)?;
            for (out, row) in result
                .pixels
                .chunks_exact_mut(width as usize)
                .zip(data.chunks_exact(pitch as usize))
            {
                for (pixel, bgra) in out.iter_mut().zip(row.chunks_exact(4)) {
                    *pixel = u32::from_le_bytes([bgra[0], bgra[1], bgra[2], 0]);
                }
            }
        }
        dst.unmap();
        r.check()?;
        Ok(result)
    }
}
