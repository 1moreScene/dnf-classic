use super::*;
use crate::canvas::SpriteStyle;
#[path = "tests/native_test.rs"]
mod native;

/// 生成带透明边缘和不同通道值的纹理，可识别通道顺序、裁剪和镜像错误。
fn texture(w: usize, h: usize) -> Sprite {
    Sprite {
        width: w,
        height: h,
        canvas: [w as i32 + 2, h as i32 + 3],
        trim: [1, 2],
        pixels: Arc::new(
            (0..w * h)
                .map(|i| [i as u8, (i * 13) as u8, (i * 7) as u8, (i * 19) as u8])
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    }
}

/// 同一组指令覆盖出现、移动、停留、消失，包含跨块及部分离屏的轮廓。
fn scene(c: &mut Canvas, s: &Sprite, phase: i32) {
    c.clear(0x253147);
    c.tile(s, [-3, -9, 111, 72]);
    c.rect(35, 0, 31, 78, [117, 19, 198, 133]);
    c.blend(31, 32, [30, 240, 78, 230]);
    for mode in 0..=5 {
        for flip in 0..=3 {
            let style = SpriteStyle {
                scale: [if flip % 2 == 0 { 1.5 } else { -1.25 }, 1.5],
                flip,
                effect: mode,
                rgba: [175, 210, 193, 221],
                alpha_ref: 21,
                rotation: if mode % 2 == 0 { 0. } else { 0.37 },
                effect_rgb: if mode >= 3 { Some([217, 35, 89]) } else { None },
                ..Default::default()
            };
            c.sprite_anchored(
                s,
                [9 + mode as i32 * 18, 14 + flip as i32 * 18],
                [-8, -9],
                style,
            );
        }
    }
    c.vignette([50, 37], [27, 70]);
    // 无裁剪的缩放描边必须包含原图四周一像素，覆盖相邻变化块。
    c.sprite_outline(
        s,
        [64 + phase, 32],
        [-4, -6],
        SpriteStyle {
            scale: [1.3, 1.3],
            effect: 2,
            effect_rgb: Some([255, 0, 0]),
            ..Default::default()
        },
    );
    if phase != 3 {
        c.clip(Some([19, 26, 18, 19]));
        let style = SpriteStyle {
            effect: 2,
            effect_rgb: Some([201, 61, 35]),
            ..Default::default()
        };
        c.sprite_outline(s, [24 + phase, 32], [-4, -6], style);
        // 两像素描边同时覆盖分轴取样、源裁剪与画布边缘，换帧时只改变一部分块。
        let white = SpriteStyle {
            effect_rgb: Some([127; 3]),
            rgba: [255, 255, 255, 150],
            scale: [-1.25, 1.5],
            ..style
        };
        c.sprite_outline_at_distance(s, [34 + phase, 32], [-4, -6], white, 2);
        c.clip(None);
        c.sprite_outline_at_distance(s, [1, 72], [-4, -6], white, 2);
        c.sprite_anchored(s, [19 + phase, 31], [-1, 0], style);
    }
}

/// 显式在硬件设备执行，逐像素核对 GPU 缓存、局部刷新、重建与软件回放。
#[test]
#[ignore = "由 Python 硬件测试显式选择设备"]
fn gpu_pixels() -> Result<()> {
    let mut gpu = Canvas::new(113, 79)?;
    let mut reference = Canvas::new(113, 79)?;
    let mut renderer = TestDevice::new(&gpu)?;
    let sprite = texture(13, 11);
    for phase in [0, 1, 1, 3, 0] {
        gpu.begin_frame();
        gpu.gpu_recording = true;
        scene(&mut gpu, &sprite, phase);
        scene(&mut reference, &sprite, phase);
        renderer.draw(&mut gpu)?;
        renderer.readback(&mut gpu)?;
        if let Some(i) = gpu
            .pixels
            .iter()
            .zip(&reference.pixels)
            .position(|(a, b)| a != b)
        {
            anyhow::bail!(
                "phase={phase} x={} y={} gpu={:06x} cpu={:06x}",
                i % gpu.width,
                i / gpu.width,
                gpu.pixels[i],
                reference.pixels[i]
            );
        }
        if phase == 1 && gpu.frame_damage[1] > 0 {
            assert!(gpu.frame_damage[1] < gpu.pixels.len());
            assert!(renderer.batch().uploads.is_empty());
        }
        if phase == 3 {
            renderer.trim();
        }
    }
    gpu.pixels.fill(0);
    gpu.reset_backend(Some(true));
    assert_eq!(gpu.pixels, reference.pixels);
    // 模拟窗口暂时遮挡。上一帧的变更必须在新指令覆盖缓冲区前生效。
    for phase in [3, 1] {
        gpu.begin_frame();
        scene(&mut gpu, &sprite, phase);
        scene(&mut reference, &sprite, phase);
        renderer.draw(&mut gpu)?;
    }
    renderer.readback(&mut gpu)?;
    assert_eq!(gpu.pixels, reference.pixels);
    atlas_growth(&mut renderer, &mut gpu, &mut reference)?;
    camera_pixels(&mut renderer, &mut gpu, &mut reference)?;
    sprite_pipeline_pixels(&mut renderer, &mut gpu, &mut reference)?;
    Ok(())
}

/// 底图建立后交替提交纯贴图、旋转、阈值和单色批次，每次都与直接绘制比较。
fn sprite_pipeline_pixels(
    renderer: &mut TestDevice,
    gpu: &mut Canvas,
    reference: &mut Canvas,
) -> Result<()> {
    renderer.trim();
    let sprite = texture(67, 53);
    for phase in 0..8 {
        gpu.begin_frame();
        gpu.gpu_recording = true;
        for canvas in [&mut *gpu, &mut *reference] {
            canvas.clear(0x352211);
            canvas.rect(0, 0, 113, 79, [65, 76, 99, 120]);
            canvas.clip(Some([6, 2, 102, 73]));
            for effect in [0, 2] {
                let style = SpriteStyle {
                    effect,
                    scale: if effect == 0 { [-1., 1.] } else { [1.5, -1.25] },
                    rgba: [180, 218, 117, 201],
                    rotation: if phase == 3 { 0.37 } else { 0. },
                    alpha_ref: if phase == 5 { 96 } else { 0 },
                    effect_rgb: (phase == 7).then_some([7, 100, 210]),
                    ..Default::default()
                };
                canvas.sprite_anchored(&sprite, [48 + phase, 40], [-33, -26], style);
            }
            canvas.clip(None);
        }
        renderer.draw(gpu)?;
        assert_eq!(
            renderer.batch().sprites_only(),
            matches!(phase, 2 | 4 | 6),
            "{phase}"
        );
        renderer.readback(gpu)?;
        assert_eq!(gpu.pixels, reference.pixels, "{phase}");
    }
    Ok(())
}

/// 纵横滚动跨越边缘和负裁剪偏移，交错透明前景、指令扩容、离屏再进入和后端重放。
fn camera_pixels(
    renderer: &mut TestDevice,
    gpu: &mut Canvas,
    reference: &mut Canvas,
) -> Result<()> {
    renderer.trim();
    let mut tile = texture(69, 61);
    tile.trim = [-7, 2];
    for (i, [x, y]) in [[0, 0], [5, 9], [15, 31], [120, 42], [1, 1]]
        .into_iter()
        .enumerate()
    {
        gpu.begin_frame();
        gpu.gpu_recording = true;
        for c in [&mut *gpu, &mut *reference] {
            c.clear(0x234567);
            for left in [0, 60] {
                if c.gpu_recording {
                    c.map_tile(&tile, [left - x, 3 - y], [x, y]);
                } else {
                    c.sprite(&tile, left - x, 3 - y);
                }
                c.rect(left, 0, 41, 44, [24, 55, 130, 52]);
            }
            c.clip(Some([2, 1, 11, 9]));
            c.map_tile(&tile, [4, -1], [x, y]);
            c.clip(None);
            if i == 1 {
                for j in 0..80 {
                    c.rect(j, j / 3, 3, 4, [120, 40, 50, 114]);
                }
            }
        }
        renderer.draw(gpu)?;
        if i == 1 || i == 2 {
            assert_eq!(renderer.batch().command_skip, 2);
            assert!(renderer.batch().uploads.is_empty());
        }
        renderer.readback(gpu)?;
        assert_eq!(gpu.pixels, reference.pixels, "camera {x},{y}");
    }
    gpu.pixels.fill(0);
    gpu.reset_backend(Some(true));
    assert_eq!(gpu.pixels, reference.pixels);
    Ok(())
}

/// 从单像素容量开始扩容，新旧原图交替出现时应只追加一次，并保留原偏移的颜色。
fn atlas_growth(renderer: &mut TestDevice, gpu: &mut Canvas, reference: &mut Canvas) -> Result<()> {
    renderer.trim();
    let mut first = texture(1, 1);
    first.pixels = Arc::new(vec![[231, 54, 17, 255]]);
    let next = texture(9, 7);
    for (visible, uploaded) in [(false, 1), (true, 63), (false, 0), (true, 0)] {
        gpu.begin_frame();
        gpu.gpu_recording = true;
        for c in [&mut *gpu, &mut *reference] {
            c.clear(0x334455);
            c.sprite_anchored(&first, [0, 0], [0, 0], SpriteStyle::default());
            if visible {
                c.sprite_anchored(&next, [3, 3], [0, 0], SpriteStyle::default());
            }
        }
        renderer.draw(gpu)?;
        assert_eq!(renderer.batch().uploads.len(), uploaded);
        renderer.readback(gpu)?;
        assert_eq!(gpu.pixels, reference.pixels);
    }
    Ok(())
}

pub(in crate::canvas) enum TestDevice {
    Wgpu(Renderer),
    #[cfg(windows)]
    Dx11(dx11::Dx11),
}

impl TestDevice {
    /// Python 选择实际设备，沿用窗口的适配器和管线创建流程。
    pub(in crate::canvas) fn new(canvas: &Canvas) -> Result<Self> {
        let backend = match std::env::var("DNF_RENDERER").as_deref() {
            #[cfg(windows)]
            Ok("dx11") => {
                let device = dx11::Dx11::new(None, canvas)?;
                eprintln!("GPU backend: Dx11 adapter={}", device.adapter);
                return Ok(Self::Dx11(device));
            }
            Ok("vulkan") => wgpu::Backends::VULKAN,
            Ok("metal") => wgpu::Backends::METAL,
            _ => backends()[0],
        };
        let a = adapter(&instance(backend), None)?;
        eprintln!("GPU {:?}", a.get_info());
        Ok(Self::Wgpu(Renderer::new(&a, canvas)?))
    }

    /// 检查真实设备的上传批次，不在测试中另行编码。
    pub(super) fn batch(&self) -> &batch::Batch {
        match self {
            Self::Wgpu(g) => &g.batch,
            #[cfg(windows)]
            Self::Dx11(g) => &g.batch,
        }
    }

    /// 用被测后端重新分配缓存。
    fn trim(&mut self) {
        match self {
            Self::Wgpu(g) => g.trim(),
            #[cfg(windows)]
            Self::Dx11(g) => g.trim(),
        }
    }

    /// 合成变化块，保留跨帧图集。
    fn dispatch(&mut self, frame: &retained::Frame, w: usize, h: usize) -> Result<()> {
        match self {
            Self::Wgpu(g) => g.dispatch(frame, w, h),
            #[cfg(windows)]
            Self::Dx11(g) => g.dispatch(frame, w, h),
        }
    }

    /// 像窗口一样提交并交换前后帧。
    pub(super) fn draw(&mut self, canvas: &mut Canvas) -> Result<()> {
        draw_frame(canvas, |frame, w, h| self.dispatch(frame, w, h))
    }

    /// 读回被测后端的逻辑画布。
    pub(super) fn readback(&mut self, canvas: &mut Canvas) -> Result<()> {
        match self {
            Self::Wgpu(g) => g.readback(canvas),
            #[cfg(windows)]
            Self::Dx11(g) => g.readback(canvas),
        }
    }

    /// 将技能测试中同一组指令提交给显卡，避免两次运行的时钟、随机数出现差异。
    pub(in crate::canvas) fn compare(
        &mut self,
        frame: &retained::Frame,
        expected: &Canvas,
    ) -> Result<()> {
        self.dispatch(frame, expected.width, expected.height)?;
        let mut actual = Canvas::new(expected.width, expected.height)?;
        self.readback(&mut actual)?;
        let mut differences = actual
            .pixels
            .iter()
            .zip(&expected.pixels)
            .enumerate()
            .filter(|(_, (a, b))| a != b);
        if let Some((i, (a, b))) = differences.next() {
            let (x, y) = ((i % expected.width) as i32, (i / expected.width) as i32);
            for command in &frame.current {
                let [l, t, w, h] = command.bounds;
                if x >= l
                    && x < l + w
                    && y >= t
                    && y < t + h
                    && let retained::Operation::Sprite {
                        sprite,
                        position,
                        offset,
                        style,
                        ..
                    } = &command.operation
                {
                    eprintln!(
                        "({x},{y}) {}x{} pos={position:?} offset={offset:?} trim={:?} {style:?}",
                        sprite.width, sprite.height, sprite.trim
                    );
                }
            }
            anyhow::bail!(
                "{} 个像素不一致，首处 ({}, {}) gpu={a:06x} cpu={b:06x}",
                differences.count() + 1,
                i % expected.width,
                i / expected.width
            );
        }
        Ok(())
    }
}

impl Canvas {
    /// 仅供离屏地图测试。分别读回两种宽度的同一硬件后端，避免混入 CPU 的浮点取样差异。
    pub(crate) fn map_readback(&self) -> Result<impl FnMut(&mut Canvas) -> Result<()> + use<>> {
        let mut device = TestDevice::new(self)?;
        // 离屏合成不会创建表面，额外用同一设备校验实际窗口着色器。
        #[allow(irrefutable_let_patterns)]
        if let TestDevice::Wgpu(renderer) = &device {
            let _ = renderer.device.create_shader_module(wgpu::include_wgsl!("present.wgsl"));
            renderer.check()?;
        }
        Ok(move |canvas: &mut Canvas| {
            device.draw(canvas)?;
            device.readback(canvas)
        })
    }
}
