//! 交换链只负责窗口缩放和提交，逻辑画布不随窗口尺寸改变。
use super::{Canvas, Renderer, Usage, adapter, bindings, buffer};
use anyhow::{Context, Result, bail};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

pub(crate) enum Presentation {
    #[cfg(target_os = "macos")]
    Busy,
    Skipped,
    Complete,
    Pending,
}

/// 窗口线程保留取帧、编码和提交。仅把 Vulkan 的呈现调用与下帧 CPU 工作重叠。
struct Presenter {
    frames: mpsc::SyncSender<wgpu::SurfaceTexture>,
    done: mpsc::Receiver<(Instant, Duration)>,
}

impl Presenter {
    /// 只允许一个未确认的交换链图像。发送端销毁时工作线程自动退出。
    #[cfg(windows)]
    fn start(queue: wgpu::Queue) -> std::io::Result<Self> {
        let (frames, input) = mpsc::sync_channel(1);
        let (output, done) = mpsc::channel();
        std::thread::Builder::new()
            .name("vulkan-present".into())
            .spawn(move || {
                while let Ok(frame) = input.recv() {
                    let start = Instant::now();
                    queue.present(frame);
                    let end = Instant::now();
                    if output.send((end, end - start)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self { frames, done })
    }
}

/// 一次提交只有一个写入目标，交换链和共享纹理使用相同的最终呈现着色器。
enum Target {
    Window(wgpu::SurfaceTexture),
    #[cfg(target_os = "macos")]
    Shared(usize, wgpu::Texture),
}

pub(crate) struct WgpuWindow {
    renderer: Renderer,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    view: wgpu::Buffer,
    group: wgpu::BindGroup,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    letters: wgpu::Buffer,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    text_revision: Option<u64>,
    pub(super) description: String,
    configured: bool,
    presenter: Option<Presenter>,
    #[cfg(target_os = "macos")]
    shared: Option<super::metal::SharedLayer>,
}

impl WgpuWindow {
    /// 选择可直接显示八位颜色的交换链。只有 sRGB 表面时由末级着色器转换。
    pub(super) fn create(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'static>,
        canvas: &Canvas,
        backend: wgpu::Backends,
    ) -> Result<Self> {
        let adapter = adapter(instance, Some(&surface))?;
        let renderer = Renderer::new(&adapter, canvas)?;
        let device = &renderer.device;
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .context("无可用窗口格式")?;
        let caps = surface.get_capabilities(&adapter);
        if let Some(format) = caps.formats.iter().copied().find(|f| {
            matches!(
                f,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
            )
        }) {
            config.format = format;
        }
        // 小端 RGB 整数内存布局为 B、G、R、255。仅向支持复制的不透明窗口交付。
        if cfg!(all(windows, target_endian = "little"))
            && backend == wgpu::Backends::VULKAN
            && config.format == wgpu::TextureFormat::Bgra8Unorm
            && caps.usages.contains(wgpu::TextureUsages::COPY_DST)
            && caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque)
            && (canvas.width * 4).is_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize)
        {
            config.usage |= wgpu::TextureUsages::COPY_DST;
            config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        }
        let module = device.create_shader_module(wgpu::include_wgsl!("present.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Canvas::present"),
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
                targets: &[Some(config.format.into())],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        renderer.check()?;
        let view = buffer(device, 32, Usage::UNIFORM | Usage::COPY_DST);
        let letters = buffer(device,4,Usage::STORAGE | Usage::COPY_DST);
        let group = bindings(
            device,
            pipeline.get_bind_group_layout(0),
            &[&renderer.pixels, &view, &letters],
        );
        renderer.check()?;
        let info = adapter.get_info();
        let description = format!(
            "renderer={:?} adapter={} usage={:?}",
            info.backend, info.name, config.usage
        );
        #[cfg(windows)]
        let presenter = if backend == wgpu::Backends::VULKAN
            && !std::env::var("DNF_VK_SYNC").is_ok_and(|s| s == "1")
        {
            Presenter::start(renderer.queue.clone())
                .map_err(|e| eprintln!("Vulkan 呈现线程不可用，使用同步呈现 {e}"))
                .ok()
        } else {
            None
        };
        #[cfg(not(windows))]
        let presenter = None;
        Ok(Self {
            renderer,
            surface,
            config,
            pipeline,
            view,
            group,
            #[cfg(any(target_os = "android", target_os = "ios"))]
            letters,
            #[cfg(any(target_os = "android", target_os = "ios"))]
            text_revision: None,
            description,
            configured: false,
            #[cfg(target_os = "macos")]
            shared: None,
            presenter,
        })
    }

    /// 保存指令顺序并编码本帧合成任务。
    pub(crate) fn draw(&mut self, canvas: &mut Canvas) -> Result<()> {
        self.renderer.draw(canvas)
    }

    /// 系统要求回收内存时允许下一帧按需重新上传。
    pub(crate) fn trim(&mut self) {
        self.renderer.trim();
    }

    /// 截图在帧计时结束后才回读。
    pub(crate) fn readback(&mut self, canvas: &mut Canvas) -> Result<()> {
        self.renderer.readback(canvas)?;
        #[cfg(target_os = "macos")]
        if let Some(layer) = &self.shared {
            layer.verify(&self.renderer, canvas)?;
        }
        Ok(())
    }

    /// 重新配置窗口前要先交付旧图层的最后一帧。
    #[cfg(target_os = "macos")]
    pub(super) fn can_pipeline(&self, size: [u32; 2]) -> bool {
        self.configured && self.shared.is_some() && [self.config.width, self.config.height] == size
    }

    /// Metal 在主线程交付上一帧共享纹理，Vulkan 查询后台呈现结果。
    pub(crate) fn completion(&mut self) -> Result<Option<(Instant, Duration)>> {
        #[cfg(target_os = "macos")]
        if let Some(layer) = &mut self.shared {
            let complete = layer.complete(&self.renderer.device)?;
            self.renderer.check()?;
            return Ok(Some(complete));
        }
        let presenter = self.presenter.as_ref().context("缺少 Vulkan 呈现线程")?;
        // 场景时钟按毫秒推进，单次等待最多一个时钟单位，超时后由 winit 继续分发消息。
        match presenter.done.recv_timeout(Duration::from_millis(1)) {
            Ok(done) => {
                self.renderer.check()?;
                Ok(Some(done))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Vulkan 呈现线程退出"),
        }
    }

    /// 调整窗口、切换垂直同步和交换链失效时才重配。暂时遮挡不计为已呈现帧。
    pub(crate) fn present(
        &mut self,
        canvas: &Canvas,
        [width, height]: [u32; 2],
        vsync: bool,
        overlap: bool,
        sample: Option<&mut crate::frame_profile::GpuSample>,
    ) -> Result<Presentation> {
        use wgpu::CurrentSurfaceTexture as Surface;
        let mode = if vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        let r = &mut self.renderer;
        let surface = &self.surface;
        if !self.configured
            || self.config.width != width
            || self.config.height != height
            || self.config.present_mode != mode
        {
            self.config.width = width;
            self.config.height = height;
            self.config.present_mode = mode;
            surface.configure(&r.device, &self.config);
            r.check()?;
            #[cfg(target_os = "macos")]
            let [width, height] = {
                self.shared = None;
                if !vsync && self.config.format == wgpu::TextureFormat::Bgra8Unorm {
                    let size = super::metal::texture_size(canvas, [width, height]);
                    match super::metal::SharedLayer::new(surface, &r.device, size[0], size[1]) {
                        Ok(layer) => {
                            self.shared = Some(layer);
                            eprintln!("present=IOSurface texture={}x{}", size[0], size[1]);
                        }
                        Err(error) => eprintln!("共享纹理不可用，保留 Metal 交换链 {error:#}"),
                    }
                }
                self.shared
                    .as_ref()
                    .map_or([width, height], |layer| layer.size())
            };
            let rect = canvas
                .viewport(width as usize, height as usize)
                .unwrap_or_default()
                .map(|n| n as u32);
            let params = [
                rect,
                [
                    canvas.width as u32,
                    canvas.height as u32,
                    self.config.format.is_srgb() as u32,
                    cfg!(any(target_os = "android", target_os = "ios")) as u32,
                ],
            ];
            r.queue
                .write_buffer(&self.view, 0, bytemuck::cast_slice(&params));
            self.configured = true;
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.text_revision != Some(canvas.text_revision()) {
            let bytes = bytemuck::cast_slice(canvas.text_pixels());
            if self.letters.size() < bytes.len() as u64 {
                self.letters = buffer(&r.device,(bytes.len() as u64).next_power_of_two(),Usage::STORAGE | Usage::COPY_DST);
                self.group = bindings(&r.device,self.pipeline.get_bind_group_layout(0),
                    &[&r.pixels,&self.view,&self.letters]);
            }
            r.queue.write_buffer(&self.letters,0,bytes);
            self.text_revision=Some(canvas.text_revision());
        }
        let start = sample.as_ref().map(|_| Instant::now());
        let mut acquire = || -> Result<Option<Target>> {
            #[cfg(target_os = "macos")]
            if let Some(layer) = &mut self.shared {
                return Ok(layer.acquire(&r.device)?.map(|(i, t)| Target::Shared(i, t)));
            }
            Ok(match surface.get_current_texture() {
                Surface::Success(f) => Some(Target::Window(f)),
                Surface::Suboptimal(f) => {
                    self.configured = false;
                    Some(Target::Window(f))
                }
                Surface::Outdated => {
                    self.configured = false;
                    None
                }
                Surface::Timeout | Surface::Occluded => None,
                Surface::Lost | Surface::Validation => bail!("GPU 窗口表面失效"),
            })
        };
        let Some(target) = acquire()? else {
            // 共享纹理暂时全被系统引用时，下次事件循环即可重试，不能按遮挡窗口等待整个刷新周期。
            #[cfg(target_os = "macos")]
            if self.shared.is_some() {
                return Ok(Presentation::Busy);
            }
            return Ok(Presentation::Skipped);
        };
        let texture = match &target {
            Target::Window(frame) => &frame.texture,
            #[cfg(target_os = "macos")]
            Target::Shared(_, texture) => texture,
        };
        let acquired = start.map(|_| Instant::now());
        let mut encoder = r.encoder();
        // 整数倍 Retina 已由图层放大，640×480 不必再运行全屏片元着色器。
        let copy = texture.usage().contains(wgpu::TextureUsages::COPY_DST)
            && texture.format() == wgpu::TextureFormat::Bgra8Unorm
            && cfg!(target_endian = "little")
            && (texture.width() * 4).is_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            && [texture.width() as usize, texture.height() as usize]
                == [canvas.width, canvas.height];
        if copy {
            encoder.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer: &r.pixels,
                    layout: wgpu::TexelCopyBufferLayout {
                        bytes_per_row: Some(texture.width() * 4),
                        ..Default::default()
                    },
                },
                texture.as_image_copy(),
                texture.size(),
            );
        } else {
            let view = texture.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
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
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..3, 0..1);
        }
        let commands = encoder.finish();
        let encoded = start.map(|_| Instant::now());
        let _submission = r.queue.submit([commands]);
        let submitted = start.map(|_| Instant::now());
        let state = match target {
            #[cfg(target_os = "macos")]
            Target::Shared(index, _) => {
                let layer = self.shared.as_mut().context("缺少共享纹理")?;
                if overlap {
                    layer.defer(index, _submission);
                    Presentation::Pending
                } else {
                    layer.present(&r.device, index, _submission)?;
                    Presentation::Complete
                }
            }
            Target::Window(frame) => {
                if overlap
                    && !vsync
                    && let Some(presenter) = &self.presenter
                {
                    presenter
                        .frames
                        .try_send(frame)
                        .context("Vulkan 呈现未完成")?;
                    Presentation::Pending
                } else {
                    r.queue.present(frame);
                    Presentation::Complete
                }
            }
        };
        if let (Some(s), Some(a), Some(b), Some(c), Some(d)) =
            (sample, start, acquired, encoded, submitted)
        {
            use crate::frame_profile::nanos;
            s.acquire_ns = nanos(b - a);
            s.encode_ns = nanos(c - b);
            s.submit_ns = nanos(d - c);
            s.swap_ns = nanos(d.elapsed());
            s.copy = copy;
            s.vsync = vsync;
            s.overlap = matches!(state, Presentation::Pending);
        }
        r.check()?;
        Ok(state)
    }
}
