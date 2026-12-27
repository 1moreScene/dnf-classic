//! 启动时选择窗口绘制后端，窗口恢复时沿用首次成功的选择。
use super::{Canvas, Presentation, backends, retained, surface::WgpuWindow};
use anyhow::{Result, bail};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::window::Window;

#[derive(Clone, Copy, Debug)]
enum Backend {
    Wgpu(wgpu::Backends),
    #[cfg(target_os = "macos")]
    Software,
    #[cfg(windows)]
    Dx11,
}

pub(crate) struct Selection {
    choices: Vec<Backend>,
}

impl Selection {
    /// macOS 默认优先 Metal，允许用 DNF_RENDERER=software 启动软件窗口。
    /// 显式 --gpu 仍强制使用硬件，独立测试进程保留指定后端的能力。
    pub(crate) fn new() -> Result<Self> {
        let api = std::env::var("DNF_RENDERER").ok();
        let mode = if cfg!(target_os = "android") {
            "vulkan"
        } else if cfg!(target_os = "ios") {
            "metal"
        } else if std::env::args_os().any(|arg| arg == "--gpu") {
            match api.as_deref() {
                Some(name @ ("dx11" | "dx12" | "metal" | "vulkan")) => name,
                _ => "gpu",
            }
        } else if cfg!(test) {
            api.as_deref().unwrap_or("software")
        } else if cfg!(target_os = "macos") && api.as_deref() != Some("software") {
            "auto"
        } else {
            "software"
        };
        Self::select(mode)
    }

    /// Windows 启动时依次尝试 DX12、原生 DX11、Vulkan。指定 API 时只选择该项。
    fn select(mode: &str) -> Result<Self> {
        let choices = match mode {
            #[cfg(target_os = "macos")]
            "auto" => vec![Backend::Wgpu(wgpu::Backends::METAL), Backend::Software],
            #[cfg(not(target_os = "macos"))]
            "auto" => vec![],
            "software" => vec![],
            #[cfg(windows)]
            "gpu" => vec![
                Backend::Wgpu(wgpu::Backends::DX12),
                Backend::Dx11,
                Backend::Wgpu(wgpu::Backends::VULKAN),
            ],
            #[cfg(not(windows))]
            "gpu" => backends().iter().copied().map(Backend::Wgpu).collect(),
            #[cfg(windows)]
            "dx11" => vec![Backend::Dx11],
            "dx12" => vec![Backend::Wgpu(wgpu::Backends::DX12)],
            "vulkan" => vec![Backend::Wgpu(wgpu::Backends::VULKAN)],
            "metal" => vec![Backend::Wgpu(wgpu::Backends::METAL)],
            _ => bail!("未知 DNF_RENDERER={mode}"),
        };
        Ok(Self { choices })
    }

    /// 硬件初始化成功后只保留当前后端，设备错误直接报告给调用方。
    pub(crate) fn open(
        &mut self,
        window: &Arc<Window>,
        canvas: &Canvas,
        mut surface: impl FnMut(&wgpu::Instance, &Arc<Window>) -> Result<wgpu::Surface<'static>>,
    ) -> Result<Option<Box<GpuWindow>>> {
        if self.choices.is_empty() {
            return Ok(None);
        }
        while let Some(&backend) = self.choices.first() {
            let result = match backend {
                // 只有首次自动选择失败才走软件路径。成功后 truncate 会移除后续候选。
                #[cfg(target_os = "macos")]
                Backend::Software => return Ok(None),
                Backend::Wgpu(api) if backends().contains(&api) => {
                    let instance = super::instance(api);
                    surface(&instance, window)
                        .and_then(|s| WgpuWindow::create(&instance, s, canvas, api))
                        .map(GpuWindow::Wgpu)
                }
                Backend::Wgpu(api) => Err(anyhow::anyhow!("本平台未启用 {api:?}")),
                #[cfg(windows)]
                Backend::Dx11 => {
                    super::dx11::Dx11::new(Some(window.clone()), canvas).map(GpuWindow::Dx11)
                }
            };
            match result {
                Ok(gpu) => {
                    self.choices.truncate(1);
                    return Ok(Some(Box::new(gpu)));
                }
                Err(error) => eprintln!("候选后端 {backend:?} 初始化失败 {error:#}"),
            }
            self.choices.remove(0);
        }
        if cfg!(target_os = "android") {
            return Ok(None);
        }
        bail!("没有可用的硬件绘制设备")
    }
}

/// 检查软件默认值和显式选择硬件时的初始化顺序。
#[cfg(all(test, windows))]
#[test]
fn windows_candidates() -> Result<()> {
    assert!(Selection::select("auto")?.choices.is_empty());
    assert!(Selection::select("software")?.choices.is_empty());
    assert!(matches!(
        Selection::select("gpu")?.choices.as_slice(),
        [Backend::Wgpu(api), Backend::Dx11, Backend::Wgpu(last)]
            if *api == wgpu::Backends::DX12 && *last == wgpu::Backends::VULKAN
    ));
    assert!(matches!(
        Selection::select("dx11")?.choices.as_slice(),
        [Backend::Dx11]
    ));
    assert!(Selection::select("unknown").is_err());
    Ok(())
}

pub(crate) enum GpuWindow {
    Wgpu(WgpuWindow),
    #[cfg(windows)]
    Dx11(super::dx11::Dx11),
}

impl GpuWindow {
    /// 记录窗口实际使用的硬件设备。
    pub(crate) fn log(&self) {
        match self {
            Self::Wgpu(g) => eprintln!("{}", g.description),
            #[cfg(windows)]
            Self::Dx11(g) => eprintln!("renderer=Dx11 adapter={}", g.adapter),
        }
    }

    /// 只有同尺寸的 Metal 共享图层允许同时写入另一张独立纹理。
    #[cfg(target_os = "macos")]
    pub(crate) fn can_pipeline(&self, size: [u32; 2]) -> bool {
        let Self::Wgpu(g) = self;
        g.can_pipeline(size)
    }

    /// 让命中动画与场景精灵共用 GPU 原图，跳过软件预采样。
    pub(crate) fn begin(&self, canvas: &mut Canvas) {
        canvas
            .retained
            .get_or_insert_with(|| retained::Frame::new(canvas.width, canvas.height))
            .begin();
        canvas.recording = true;
        canvas.gpu_recording = true;
    }

    /// 各硬件后端读取同一组变化块。
    pub(crate) fn draw(&mut self, canvas: &mut Canvas) -> Result<()> {
        match self {
            Self::Wgpu(g) => g.draw(canvas),
            #[cfg(windows)]
            Self::Dx11(g) => super::draw_frame(canvas, |frame, w, h| g.dispatch(frame, w, h)),
        }
    }

    /// 内存告警时释放可再生的纹理缓存。
    pub(crate) fn trim(&mut self) {
        match self {
            Self::Wgpu(g) => g.trim(),
            #[cfg(windows)]
            Self::Dx11(g) => g.trim(),
        }
    }

    /// 只在后台设备自检、测试或显式请求截图时读回。
    pub(crate) fn readback(&mut self, canvas: &mut Canvas) -> Result<()> {
        match self {
            Self::Wgpu(g) => g.readback(canvas),
            #[cfg(windows)]
            Self::Dx11(g) => g.readback(canvas),
        }
    }

    /// 仅并行呈现使用完成通知。
    pub(crate) fn completion(&mut self) -> Result<Option<(Instant, Duration)>> {
        match self {
            Self::Wgpu(g) => g.completion(),
            #[cfg(windows)]
            Self::Dx11(_) => bail!("DX11 为同步呈现"),
        }
    }

    /// 共用窗口缩放、垂直同步与帧统计参数。
    pub(crate) fn present(
        &mut self,
        canvas: &Canvas,
        size: [u32; 2],
        vsync: bool,
        overlap: bool,
        sample: Option<&mut crate::frame_profile::GpuSample>,
    ) -> Result<Presentation> {
        match self {
            Self::Wgpu(g) => g.present(canvas, size, vsync, overlap, sample),
            #[cfg(windows)]
            Self::Dx11(g) => g.present(canvas, size, vsync, sample),
        }
    }
}
