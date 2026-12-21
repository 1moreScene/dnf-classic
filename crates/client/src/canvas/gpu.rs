//! 共享指令的 GPU 合成器。逻辑画布常驻显存，仅设备自检、显式截图和测试读回像素。
mod backend;
mod batch;
#[cfg(windows)]
mod dx11;
#[cfg(target_os = "macos")]
mod metal;
mod surface;
#[cfg(test)]
mod tests;
use super::{Canvas, Sprite, retained};
use anyhow::{Result, ensure};
#[cfg(windows)]
pub(crate) use backend::Snapshot;
pub(crate) use backend::{GpuWindow, Selection};
use std::sync::{Arc, OnceLock};
pub(crate) use surface::Presentation;
#[cfg(test)]
pub(super) use tests::TestDevice;
use wgpu::{Buffer, BufferUsages as Usage, Device, Queue};

// 限制输入到呈现的排队深度，同时允许 Metal 处理连续的独立颜色附件。
#[cfg(target_os = "macos")]
pub(crate) const MAX_IN_FLIGHT: usize = 3;

/// 平台差异只在设备入口处理，全部后端运行同一套着色器。
fn backends() -> &'static [wgpu::Backends] {
    if cfg!(windows) {
        &[wgpu::Backends::DX12, wgpu::Backends::VULKAN]
    } else if cfg!(target_vendor = "apple") {
        &[wgpu::Backends::METAL]
    } else {
        &[wgpu::Backends::VULKAN]
    }
}

/// 为每个候选后端分别建立实例，防止平台默认优先级覆盖用户指定的后端。
fn instance(backend: wgpu::Backends) -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backend;
    wgpu::Instance::new(desc)
}

/// 仅接收硬件适配器，系统软件设备交回现有软件画布。
fn adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter> {
    let a = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        compatible_surface: surface,
        ..Default::default()
    }))?;
    ensure!(
        a.get_info().device_type != wgpu::DeviceType::Cpu,
        "未找到硬件 GPU"
    );
    Ok(a)
}

/// 按用途创建缓冲区，数据统一在队列上传，避免每帧映射等待。
fn buffer(device: &Device, size: u64, usage: Usage) -> Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage,
        mapped_at_creation: false,
    })
}

/// 绑定着色器声明的连续缓冲区槽位。
fn bindings(
    device: &Device,
    layout: wgpu::BindGroupLayout,
    buffers: &[&Buffer],
) -> wgpu::BindGroup {
    let entries: Vec<_> = buffers
        .iter()
        .enumerate()
        .map(|(i, b)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: b.as_entire_binding(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &entries,
    })
}

/// 首个原图可能只有一个像素，初始缓冲区也必须允许下一帧从中复制。
fn input_buffer(device: &Device, index: usize, size: u64) -> Buffer {
    let mut usage = Usage::STORAGE | Usage::COPY_DST;
    if index <= 1 {
        usage |= Usage::COPY_SRC;
    }
    buffer(device, size, usage)
}

pub(super) struct Renderer {
    device: Device,
    queue: Queue,
    pipeline: wgpu::ComputePipeline,
    plain: Option<wgpu::ComputePipeline>,
    sprites: wgpu::ComputePipeline,
    pixels: Buffer,
    inputs: [Buffer; 3],
    group: [Option<wgpu::BindGroup>; 3],
    pending: Option<wgpu::CommandEncoder>,
    batch: batch::Batch,
    error: Arc<OnceLock<String>>,
}

impl Renderer {
    /// 内存告警时释放纹理及命令缓存，逻辑画布仍保留上次已合成区域。
    fn trim(&mut self) {
        self.group = [None, None, None];
        self.inputs = std::array::from_fn(|i| input_buffer(&self.device, i, 4));
        self.batch = batch::Batch::default();
    }

    /// 只启用本绘制器需要的标准能力。显存按实际上传量增长，上限取设备可绑定大小。
    fn new(a: &wgpu::Adapter, canvas: &Canvas) -> Result<Self> {
        let limits = a.limits();
        let mut required = wgpu::Limits::downlevel_defaults().using_resolution(limits.clone());
        required.max_storage_buffers_per_shader_stage = 4;
        required.max_storage_buffer_binding_size = limits
            .max_storage_buffer_binding_size
            .min(required.max_buffer_size);
        let (device, queue) = pollster::block_on(a.request_device(&wgpu::DeviceDescriptor {
            required_limits: required,
            ..Default::default()
        }))?;
        let error = Arc::new(OnceLock::new());
        let lost = error.clone();
        device.set_device_lost_callback(move |reason, message| {
            let _ = lost.set(format!("{reason:?} {message}"));
        });
        let errors = error.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            let _ = errors.set(e.to_string());
        }));
        let module = device.create_shader_module(wgpu::include_wgsl!("gpu/composite.wgsl"));
        let create = |outlines: f64, sprites: f64| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Canvas"),
                layout: None,
                module: &module,
                entry_point: Some("composite"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[("outlines", outlines), ("sprites_only", sprites)],
                    ..Default::default()
                },
                cache: None,
            })
        };
        let pipeline = create(1., 0.);
        let plain = cfg!(target_os = "macos").then(|| create(0., 0.));
        let sprites = create(0., 1.);
        // 前半段为逻辑画布，后半段为逐块缓存的底图。
        let size = (canvas.pixels.len() * 8) as u64;
        ensure!(
            size <= device.limits().max_storage_buffer_binding_size,
            "逻辑画布超出显存绑定范围"
        );
        let pixels = buffer(&device, size, Usage::STORAGE | Usage::COPY_SRC);
        let inputs = std::array::from_fn(|i| input_buffer(&device, i, 4));
        let renderer = Self {
            device,
            queue,
            pipeline,
            plain,
            sprites,
            pixels,
            inputs,
            group: [None, None, None],
            pending: None,
            batch: Default::default(),
            error,
        };
        renderer.check()?;
        Ok(renderer)
    }

    /// 在设备丢失或底层校验失败后停止提交，交由窗口重建软件表面。
    fn check(&self) -> Result<()> {
        if let Some(e) = self.error.get() {
            anyhow::bail!("{e}");
        }
        Ok(())
    }

    /// 沿用软件路径的帧边界和指令队列。未变化帧不提交计算任务。
    fn draw(&mut self, canvas: &mut Canvas) -> Result<()> {
        self.check()?;
        draw_frame(canvas, |frame, w, h| self.dispatch(frame, w, h))
    }

    /// 每帧一次计算调度，各变化块独立合成。纹理仅在首次引用或缓存压紧时上传。
    fn dispatch(&mut self, frame: &retained::Frame, w: usize, h: usize) -> Result<()> {
        // 窗口遮挡、零尺寸或交换链过期时可能跳过提交。覆盖指令缓冲区前先完成上一帧。
        if let Some(previous) = self.pending.take() {
            self.queue.submit([previous.finish()]);
        }
        if frame.regions.is_empty() {
            return Ok(());
        }
        let limit = self.device.limits().max_storage_buffer_binding_size;
        let b = &mut self.batch;
        b.prepare(
            frame,
            w,
            h,
            (self.inputs[0].size() / 4) as usize,
            (limit / 4) as usize,
        )?;
        #[cfg(test)]
        if !b.uploads.is_empty() && std::env::var_os("DNF_TRACE_UPLOAD").is_some() {
            eprintln!("upload {} {}", b.base, b.uploads.len());
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let data: [&[u8]; 3] = [
            bytemuck::cast_slice(&b.uploads),
            b.command_bytes(),
            bytemuck::cast_slice(&b.indices),
        ];
        for (i, (input, bytes)) in self.inputs.iter_mut().zip(data).enumerate() {
            let offset = b.byte_offset(i) as u64;
            let size = (offset + bytes.len() as u64).max(if i == 1 { 96 } else { 4 });
            ensure!(size <= limit, "绘制指令超过 GPU 存储缓冲区上限");
            if size > input.size() {
                let next = input_buffer(&self.device, i, size.next_power_of_two().min(limit));
                // 旧纹理和世界坐标指令在显存内搬迁，偏移不变。队列写入仅覆盖新增尾部，先于合成生效。
                if offset != 0 {
                    encoder.copy_buffer_to_buffer(input, 0, &next, 0, offset);
                }
                *input = next;
                self.group = [None, None, None];
            }
            if !bytes.is_empty() {
                self.queue.write_buffer(input, offset, bytes);
            }
        }
        // 底图恢复后常只剩普通贴图和加法层。按本次实际提交的全部指令选择管线。
        let (slot, pipeline) = if b.sprites_only() {
            (2, &self.sprites)
        } else if let Some(plain) = &self.plain
            && !b.commands.iter().any(|c| matches!(c[1][0], 4 | 6))
        {
            (1, plain)
        } else {
            (0, &self.pipeline)
        };
        let group = self.group[slot].get_or_insert_with(|| {
            bindings(
                &self.device,
                pipeline.get_bind_group_layout(0),
                &[
                    &self.inputs[0],
                    &self.inputs[1],
                    &self.inputs[2],
                    &self.pixels,
                ],
            )
        });
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &*group, &[]);
            let groups = retained::TILE as u32 / 8;
            pass.dispatch_workgroups(groups, groups, b.count);
        }
        self.pending = Some(encoder);
        self.check()
    }

    /// 复用同一个编码器，把合成和呈现放进一次队列提交，静止画面只有呈现。
    fn encoder(&mut self) -> wgpu::CommandEncoder {
        self.pending
            .take()
            .unwrap_or_else(|| self.device.create_command_encoder(&Default::default()))
    }

    /// 仅在帧外诊断时等待队列，读取逻辑 RGB，避免把窗口缩放引入对照。
    fn readback(&mut self, canvas: &mut Canvas) -> Result<()> {
        let size = self.pixels.size() / 2;
        let dst = buffer(&self.device, size, Usage::COPY_DST | Usage::MAP_READ);
        let mut encoder = self.encoder();
        encoder.copy_buffer_to_buffer(&self.pixels, 0, &dst, 0, size);
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        dst.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        rx.recv()??;
        bytemuck::cast_slice_mut(&mut canvas.pixels).copy_from_slice(&dst.get_mapped_range(..)?);
        // 软件画布保留 0x00RRGGBB，颜色附件的固定不透明位只用于呈现。
        for pixel in &mut canvas.pixels {
            *pixel &= 0x00ff_ffff;
        }
        dst.unmap();
        self.check()
    }
}

/// 两种硬件实现共用帧边界。合成失败时保留本帧指令供软件恢复。
fn draw_frame(
    canvas: &mut Canvas,
    dispatch: impl FnOnce(&retained::Frame, usize, usize) -> Result<()>,
) -> Result<()> {
    canvas.recording = false;
    canvas.gpu_recording = false;
    let mut frame = canvas.retained.take().expect("已开始记录绘制指令");
    frame.damage(canvas);
    let result = dispatch(&frame, canvas.width, canvas.height);
    if result.is_ok() {
        frame.commit();
    }
    canvas.retained = Some(frame);
    result
}

/// 离屏基准直接统计本帧实际写入的原图、指令和索引字节，未调度时不计上一帧。
#[cfg(test)]
pub(crate) struct ProfileDevice(TestDevice);

#[cfg(test)]
impl ProfileDevice {
    /// 与像素回归使用同一硬件设备。
    pub(crate) fn new(canvas: &Canvas) -> Result<Self> {
        Ok(Self(TestDevice::new(canvas)?))
    }

    /// 保留跨帧缓存和真实调度顺序。
    pub(crate) fn draw(&mut self, canvas: &mut Canvas) -> Result<[usize; 3]> {
        self.0.draw(canvas)?;
        if canvas.frame_damage[1] == 0 {
            return Ok([0; 3]);
        }
        let b = self.0.batch();
        Ok([
            std::mem::size_of_val(b.uploads.as_slice()),
            b.command_bytes().len(),
            std::mem::size_of_val(b.indices.as_slice()),
        ])
    }

    /// 在采样边界等待硬件完成并读取整张逻辑画布。
    pub(crate) fn readback(&mut self, canvas: &mut Canvas) -> Result<()> {
        self.0.readback(canvas)
    }

    /// 只等待队列完成，不把截图复制计入显卡的同步耗时。
    pub(crate) fn complete(&mut self) -> Result<()> {
        match &mut self.0 {
            TestDevice::Wgpu(g) => {
                if let Some(encoder) = g.pending.take() {
                    g.queue.submit([encoder.finish()]);
                }
                g.device.poll(wgpu::PollType::wait_indefinitely())?;
                g.check()
            }
            #[cfg(windows)]
            TestDevice::Dx11(_) => anyhow::bail!("同步计时仅支持 wgpu 后端"),
        }
    }
}
