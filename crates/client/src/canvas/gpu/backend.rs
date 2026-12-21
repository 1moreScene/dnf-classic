//! 选择窗口后端。只有自动模式允许从硬件退回软件，固定后端的诊断结果保持可复核。
use super::{Canvas, Presentation, backends, retained, surface::WgpuWindow};
use anyhow::{Result, bail, ensure};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::window::Window;

#[derive(Clone, Copy, Debug)]
enum Backend {
    Wgpu(wgpu::Backends),
    #[cfg(windows)]
    Dx11,
}

#[derive(Clone)]
pub(crate) struct Selection {
    choices: Vec<Backend>,
    pub automatic: bool,
    pub adaptive: bool,
}

impl Selection {
    /// 只在创建窗口时读取配置。软件诊断不得在采样过程中换成硬件。
    pub(crate) fn new() -> Result<Self> {
        let mode = std::env::var("DNF_RENDERER").unwrap_or_else(|_| "auto".into());
        let diagnostic = [
            "DNF_DISABLE_DRAW_CACHE",
            "DNF_VERIFY_DRAW_CACHE",
            "DNF_VERIFY_PRESENT_DAMAGE",
            "DNF_DRAW_PROFILE",
        ]
        .iter()
        .any(|k| std::env::var_os(k).is_some());
        // 仅隐藏窗口压力测试可要求自动策略单独验证一个已指定的硬件后端。
        #[cfg(all(test, windows))]
        if mode == "auto"
            && !diagnostic
            && std::env::var_os("DNF_RENDER_BENCHMARK").is_some()
            && let Ok(api) = std::env::var("DNF_TEST_AUTO_BACKEND")
        {
            let mut selected = Self::select(&api, false)?;
            ensure!(selected.choices.len() == 1, "测试需要指定单个硬件后端");
            selected.adaptive = true;
            selected.automatic = true;
            return Ok(selected);
        }
        Self::select(&mode, diagnostic)
    }

    /// Windows 依次尝试 DX12、原生 DX11、Vulkan。显式指定 API 时只选择该项。
    fn select(mode: &str, diagnostic: bool) -> Result<Self> {
        let automatic = mode == "auto";
        let adaptive = cfg!(windows) && automatic && !diagnostic;
        let choices = match mode {
            "software" => vec![],
            "auto" if diagnostic => vec![],
            #[cfg(windows)]
            "auto" | "gpu" => vec![
                Backend::Wgpu(wgpu::Backends::DX12),
                Backend::Dx11,
                Backend::Wgpu(wgpu::Backends::VULKAN),
            ],
            #[cfg(not(windows))]
            "auto" | "gpu" => backends().iter().copied().map(Backend::Wgpu).collect(),
            #[cfg(windows)]
            "dx11" => vec![Backend::Dx11],
            "dx12" => vec![Backend::Wgpu(wgpu::Backends::DX12)],
            "vulkan" => vec![Backend::Wgpu(wgpu::Backends::VULKAN)],
            "metal" => vec![Backend::Wgpu(wgpu::Backends::METAL)],
            _ => bail!("未知 DNF_RENDERER={mode}"),
        };
        Ok(Self {
            choices,
            automatic,
            adaptive,
        })
    }

    /// 移除初始化失败的候选，成功设备留在首位供下一次进入重载时使用。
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
                Ok(gpu) => return Ok(Some(Box::new(gpu))),
                Err(error) => eprintln!("候选后端 {backend:?} 初始化失败 {error:#}"),
            }
            self.choices.remove(0);
        }
        ensure!(self.automatic, "没有可用的硬件绘制设备");
        Ok(None)
    }

    /// 出错设备退出本窗口的选择，所有驱动均不可用时停止预热。
    #[cfg(windows)]
    pub(crate) fn retire(&mut self) {
        if !self.choices.is_empty() {
            self.choices.remove(0);
        }
        self.adaptive &= !self.choices.is_empty();
    }
}

/// 核实自动降级顺序、固定后端以及诊断开关的优先级。
#[cfg(all(test, windows))]
#[test]
fn windows_candidates() -> Result<()> {
    let mut automatic = Selection::select("auto", false)?;
    assert!(automatic.adaptive);
    assert!(
        matches!(automatic.choices.as_slice(), [Backend::Wgpu(api), Backend::Dx11, Backend::Wgpu(last)]
        if *api == wgpu::Backends::DX12 && *last == wgpu::Backends::VULKAN)
    );
    automatic.retire();
    assert!(matches!(automatic.choices.first(), Some(Backend::Dx11)));
    automatic.retire();
    automatic.retire();
    assert!(!automatic.adaptive && automatic.choices.is_empty());
    assert!(Selection::select("auto", true)?.choices.is_empty());
    assert!(Selection::select("software", false)?.choices.is_empty());
    assert!(!Selection::select("gpu", false)?.adaptive);
    assert!(matches!(
        Selection::select("dx11", false)?.choices.as_slice(),
        [Backend::Dx11]
    ));
    assert!(Selection::select("unknown", false).is_err());
    Ok(())
}

pub(crate) enum GpuWindow {
    Wgpu(WgpuWindow),
    #[cfg(windows)]
    Dx11(super::dx11::Dx11),
}

/// 只持有两次真实软件帧中的不可变指令及贴图引用，无须复制游戏状态或重新执行场景。
#[cfg(windows)]
pub(crate) struct Snapshot {
    commands: Vec<(retained::Operation, Option<[i32; 4]>, Option<[i32; 2]>)>,
    #[cfg(test)]
    pub(crate) expected: Option<Vec<u32>>,
}

#[cfg(windows)]
impl Snapshot {
    /// 按刚提交的可见指令数预留空间。
    pub(crate) fn new(commands: usize) -> Self {
        Self {
            commands: Vec::with_capacity(commands),
            #[cfg(test)]
            expected: None,
        }
    }

    /// 裁剪边界与记录指令时保持一致。
    pub(in crate::canvas) fn push(
        &mut self,
        operation: retained::Operation,
        clip: Option<[i32; 4]>,
        camera: Option<[i32; 2]>,
    ) {
        self.commands.push((operation, clip, camera));
    }
}

#[cfg(windows)]
impl GpuWindow {
    /// 仅在没有未确认呈现时由后台线程释放交换链。
    pub(crate) fn park(&mut self) {
        match self {
            Self::Wgpu(g) => g.park(),
            Self::Dx11(g) => g.park(),
        }
    }

    /// 从缓存恢复设备。DX11 延续首帧按需建立交换链的路径。
    pub(crate) fn attach(&mut self, window: &Arc<Window>) -> Result<()> {
        match self {
            Self::Wgpu(g) => g.attach(window),
            Self::Dx11(g) => g.check(),
        }
    }

    /// 独立画布先上传两帧的图集，再测两次相邻帧合成。末尾读回确保计时包括硬件执行。
    pub(crate) fn measure(&mut self, size: [usize; 2], frames: &[Snapshot; 2]) -> Result<Duration> {
        let mut canvas = Canvas::new(size[0], size[1])?;
        let mut elapsed = Duration::ZERO;
        for _ in 0..2 {
            elapsed = Duration::ZERO;
            for snapshot in frames {
                self.begin(&mut canvas);
                let frame = canvas.retained.as_mut().unwrap();
                for (op, clip, camera) in &snapshot.commands {
                    if let Some(camera) = camera {
                        frame.push_world(op.clone(), *camera);
                    } else {
                        frame.push(op.clone(), *clip);
                    }
                }
                let start = Instant::now();
                self.draw(&mut canvas)?;
                elapsed += start.elapsed();
            }
            let start = Instant::now();
            self.readback(&mut canvas)?;
            elapsed += start.elapsed();
        }
        #[cfg(test)]
        if let Some(expected) = &frames[1].expected {
            ensure!(
                expected == &canvas.pixels,
                "离屏负载采样与软件帧的像素不一致"
            );
            eprintln!("adaptive=verified");
        }
        Ok(elapsed / 2)
    }
}

impl GpuWindow {
    /// 预热设备时不输出 renderer，只有真正接管绘制的设备才写入日志。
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
