//! Windows 原生 D3D11。复用同一份 WGSL、指令、图集、变化块与窗口视口。
use super::{Canvas, batch::Batch, retained};
use anyhow::{Context, Result, ensure};
use std::{
    ffi::CString,
    sync::{Arc, OnceLock},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct3D::{Fxc::pD3DCompile, *},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{Interface, Owned, PCSTR, s, w},
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

/// Naga 以 WGSL 的 binding 号分配 t、u 和 b 寄存器。使用反射返回的入口名，避免保留字冲突。
fn compile(
    compiler: pD3DCompile,
    source: &str,
    name: &str,
    profile: &std::ffi::CStr,
) -> Result<Vec<u8>> {
    use wgpu::naga::{back::hlsl, front::wgsl, valid};
    let module = wgsl::parse_str(source)?;
    let info = valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
        .validate(&module)?;
    let options = hlsl::Options {
        shader_model: hlsl::ShaderModel::V5_0,
        ..Default::default()
    };
    let mut text = String::new();
    let reflection =
        hlsl::Writer::new(&mut text, &options, &Default::default()).write(&module, &info, None)?;
    let index = module
        .entry_points
        .iter()
        .position(|e| e.name == name)
        .context("缺少 WGSL 入口")?;
    let entry = CString::new(
        reflection.entry_point_names[index]
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e:?}"))?
            .as_str(),
    )?;
    let mut code = None;
    let mut messages = None;
    // SAFETY: 输入文本长度按字节提供。编译器同步使用入口、目标与输出指针，返回的 Blob 在复制前一直存活。
    unsafe {
        let result = compiler.context("系统编译器缺少 D3DCompile")?(
            text.as_ptr().cast(),
            text.len(),
            PCSTR::null(),
            std::ptr::null(),
            Default::default(),
            PCSTR(entry.as_ptr().cast()),
            PCSTR(profile.as_ptr().cast()),
            0,
            0,
            (&mut code).into(),
            (&mut messages).into(),
        )
        .ok();
        let bytes = |blob: ID3DBlob| {
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
                .to_vec()
        };
        result.with_context(|| {
            format!(
                "DX11 {name} {}",
                String::from_utf8_lossy(&messages.map(bytes).unwrap_or_default())
            )
        })?;
        Ok(bytes(code.context("DX11 未生成字节码")?))
    }
}

/// 只在创建 DX11 设备时加载系统编译器。缺少 DLL 仍可启动软件、DX12 和 Vulkan。
fn shaders() -> Result<&'static [Vec<u8>; 3]> {
    static CODE: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
    if let Some(code) = CODE.get() {
        return Ok(code);
    }
    // SAFETY: 从系统目录取得与 SDK pD3DCompile 同签名的入口。所有 Blob 先于模块释放。
    let library = unsafe {
        Owned::new(LoadLibraryExW(
            w!("d3dcompiler_47.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )?)
    };
    let compiler: pD3DCompile =
        unsafe { std::mem::transmute(GetProcAddress(*library, s!("D3DCompile"))) };
    let code = [
        compile(
            compiler,
            include_str!("composite.wgsl"),
            "composite",
            c"cs_5_0",
        )?,
        compile(compiler, include_str!("present.wgsl"), "vertex", c"vs_5_0")?,
        compile(
            compiler,
            include_str!("present.wgsl"),
            "fragment",
            c"ps_5_0",
        )?,
    ];
    Ok(CODE.get_or_init(|| code))
}

/// 为常量、原始数据与读回暂存分别创建有界缓冲区。
fn buffer(device: &ID3D11Device, desc: D3D11_BUFFER_DESC) -> Result<ID3D11Buffer> {
    let mut out = None;
    // SAFETY: 描述符与 COM 输出在调用期间有效，初值由首次上传或整屏合成提供。
    unsafe { device.CreateBuffer(&desc, None, Some(&mut out))? };
    out.context("DX11 缓冲区创建失败")
}

struct Storage {
    buffer: ID3D11Buffer,
    srv: ID3D11ShaderResourceView,
    size: usize,
}

impl Storage {
    /// Naga 的 ByteAddressBuffer 每个元素占四字节，输出画布同时允许无序写入。
    fn new(device: &ID3D11Device, size: usize, output: bool) -> Result<Self> {
        let bind = if output {
            D3D11_BIND_UNORDERED_ACCESS.0
        } else {
            0
        };
        let buffer = buffer(
            device,
            D3D11_BUFFER_DESC {
                ByteWidth: size.try_into()?,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | bind) as u32,
                MiscFlags: D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0 as u32,
                ..Default::default()
            },
        )?;
        let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D_SRV_DIMENSION_BUFFEREX,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                BufferEx: D3D11_BUFFEREX_SRV {
                    FirstElement: 0,
                    NumElements: (size / 4) as u32,
                    Flags: D3D11_BUFFEREX_SRV_FLAG_RAW.0 as u32,
                },
            },
        };
        let mut srv = None;
        // SAFETY: BufferEx 与视图维度一致，范围严格覆盖此缓冲区。
        unsafe { device.CreateShaderResourceView(&buffer, Some(&desc), Some(&mut srv))? };
        Ok(Self {
            buffer,
            srv: srv.context("DX11 读取视图创建失败")?,
            size,
        })
    }
}

/// 只在实际切到 DX11 后才在窗口线程创建交换链，避免预热期间接管软件窗口。
struct Surface {
    chain: IDXGISwapChain,
    target: Option<ID3D11RenderTargetView>,
    size: [u32; 2],
}

pub(crate) struct Dx11 {
    surface: Option<Surface>,
    window: Option<Arc<Window>>,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    compute: ID3D11ComputeShader,
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    view: ID3D11Buffer,
    pixels: Storage,
    output: ID3D11UnorderedAccessView,
    inputs: [Option<Storage>; 3],
    pub(super) batch: Batch,
    pub adapter: String,
}

impl Dx11 {
    /// 只向系统请求支持 SM5 计算着色器的硬件设备，禁用 WARP 软件模拟。
    pub(super) fn new(window: Option<Arc<Window>>, canvas: &Canvas) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY: 所有输出参数都指向独立的 COM 容器，特性级别数组在调用期间有效。
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_FLAG::default(),
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = device.context("缺少 DX11 设备")?;
        let context = context.context("缺少 DX11 上下文")?;
        let [cs, vs, ps] = shaders()?;
        let (mut compute, mut vertex, mut fragment, mut output) = (None, None, None, None);
        let view = buffer(
            &device,
            D3D11_BUFFER_DESC {
                ByteWidth: 32,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            },
        )?;
        let pixels = Storage::new(&device, canvas.pixels.len() * 8, true)?;
        let desc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
            Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D11_BUFFER_UAV {
                    FirstElement: 0,
                    NumElements: (pixels.size / 4) as u32,
                    Flags: D3D11_BUFFER_UAV_FLAG_RAW.0 as u32,
                },
            },
        };
        // SAFETY: 字节码由对应 SM5 阶段编译，视图按逻辑画布实际像素数设置。
        let info = unsafe {
            // wgpu 的呈现管线关闭剔除，D3D11 的默认状态则会剔除逆时针全屏三角形。
            let mut rasterizer = None;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut rasterizer),
            )?;
            context.RSSetState(rasterizer.as_ref());
            device.CreateComputeShader(cs, None, Some(&mut compute))?;
            device.CreateVertexShader(vs, None, Some(&mut vertex))?;
            device.CreatePixelShader(ps, None, Some(&mut fragment))?;
            device.CreateUnorderedAccessView(&pixels.buffer, Some(&desc), Some(&mut output))?;
            device.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()?
        };
        let adapter = String::from_utf16_lossy(&info.Description)
            .trim_end_matches('\0')
            .to_owned();
        Ok(Self {
            surface: None,
            window,
            device,
            context,
            pixels,
            view,
            compute: compute.context("缺少 CS")?,
            vertex: vertex.context("缺少 VS")?,
            fragment: fragment.context("缺少 PS")?,
            output: output.context("缺少 UAV")?,
            inputs: Default::default(),
            batch: Default::default(),
            adapter,
        })
    }

    /// 丢弃可重新上传的数据，保留上一次逻辑画面。
    pub(super) fn trim(&mut self) {
        self.inputs = Default::default();
        self.batch = Batch::default();
    }

    /// 解除窗口交换链，保留硬件设备、编译后的管线和原图缓存。
    pub(super) fn park(&mut self) {
        self.surface = None;
    }

    /// 驱动重置时淘汰旧设备，禁止沿用旧的性能判断。
    pub(super) fn check(&self) -> Result<()> {
        // SAFETY: 仅查询本实例所持有的有效 COM 设备。
        unsafe {
            self.device.GetDeviceRemovedReason()?;
        }
        Ok(())
    }

    /// 使用与 wgpu 相同的变化块和原图偏移，扩容时直接复制旧图集的有效前缀。
    pub(super) fn dispatch(&mut self, frame: &retained::Frame, w: usize, h: usize) -> Result<()> {
        if frame.regions.is_empty() {
            return Ok(());
        }
        let capacity = self.inputs[0].as_ref().map_or(0, |s| s.size / 4);
        let limit = D3D11_REQ_RESOURCE_SIZE_IN_MEGABYTES_EXPRESSION_A_TERM as usize * 1024 * 1024;
        let b = &mut self.batch;
        b.prepare(frame, w, h, capacity, limit / 4)?;
        let data: [&[u8]; 3] = [
            bytemuck::cast_slice(&b.uploads),
            bytemuck::cast_slice(&b.commands),
            bytemuck::cast_slice(&b.indices),
        ];
        let ctx = &self.context;
        // SAFETY: 更新范围及复制长度均以字节计，不超过已分配容量。上下文仅由当前窗口线程调用。
        unsafe {
            for (i, bytes) in data.into_iter().enumerate() {
                let offset = if i == 0 { b.base * 4 } else { 0 };
                let end = offset + bytes.len();
                ensure!(end <= limit, "超过 DX11 缓冲区上限");
                let slot = &mut self.inputs[i];
                if slot.as_ref().is_none_or(|s| s.size < end) {
                    let next = Storage::new(&self.device, end.max(4).next_power_of_two(), false)?;
                    if offset != 0 {
                        let old = slot.as_ref().context("缺少 DX11 旧图集")?;
                        ensure!(offset <= old.size, "DX11 旧图集范围错误");
                        let prefix = D3D11_BOX {
                            right: offset as u32,
                            bottom: 1,
                            back: 1,
                            ..Default::default()
                        };
                        ctx.CopySubresourceRegion(
                            &next.buffer,
                            0,
                            0,
                            0,
                            0,
                            &old.buffer,
                            0,
                            Some(&prefix),
                        );
                    }
                    *slot = Some(next);
                }
                if !bytes.is_empty() {
                    let range = D3D11_BOX {
                        left: offset as u32,
                        right: end as u32,
                        bottom: 1,
                        back: 1,
                        ..Default::default()
                    };
                    ctx.UpdateSubresource(
                        &slot.as_ref().unwrap().buffer,
                        0,
                        Some(&range),
                        bytes.as_ptr().cast(),
                        0,
                        0,
                    );
                }
            }
            let inputs = self
                .inputs
                .each_ref()
                .map(|s| Some(s.as_ref().unwrap().srv.clone()));
            ctx.CSSetShaderResources(0, Some(&inputs));
            ctx.CSSetUnorderedAccessViews(3, 1, Some(&Some(self.output.clone())), None);
            ctx.CSSetShader(&self.compute, None);
            let groups = retained::TILE as u32 / 8;
            ctx.Dispatch(groups, groups, b.count);
            ctx.CSSetUnorderedAccessViews(3, 1, Some(&None), None);
            ctx.CSSetShaderResources(0, Some(&[None, None, None]));
            self.device.GetDeviceRemovedReason()?;
        }
        Ok(())
    }

    /// 窗口大小变化时先释放旧后缓冲区的所有绑定，再更新整数视口和留边。
    fn configure(&mut self, canvas: &Canvas, size: [u32; 2]) -> Result<()> {
        let [width, height] = size;
        let window = self.window.as_ref().context("离屏设备没有窗口")?;
        let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
            anyhow::bail!("缺少 HWND");
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        // SAFETY: HWND 由当前窗口持有。交换链、后缓冲和视图均来自同一设备。
        unsafe {
            if self.surface.is_none() {
                // 限制驱动预先排队的帧数，避免重载期间输入和切回软件都要等待多帧。
                if let Ok(dxgi) = self.device.cast::<IDXGIDevice1>() {
                    let _ = dxgi.SetMaximumFrameLatency(1);
                }
                let factory: IDXGIFactory = self
                    .device
                    .cast::<IDXGIDevice>()?
                    .GetAdapter()?
                    .GetParent()?;
                let desc = DXGI_SWAP_CHAIN_DESC {
                    BufferDesc: DXGI_MODE_DESC {
                        Width: width,
                        Height: height,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        ..Default::default()
                    },
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 1,
                    OutputWindow: hwnd,
                    Windowed: true.into(),
                    SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
                    ..Default::default()
                };
                let mut chain = None;
                factory
                    .CreateSwapChain(&self.device, &desc, &mut chain)
                    .ok()?;
                factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
                self.surface = Some(Surface {
                    chain: chain.context("缺少 DX11 交换链")?,
                    target: None,
                    size,
                });
            }
            let surface = self.surface.as_mut().unwrap();
            if surface.size != size {
                surface.target = None;
                surface.chain.ResizeBuffers(
                    0,
                    width,
                    height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG::default(),
                )?;
                surface.size = size;
            }
            if surface.target.is_none() {
                let texture: ID3D11Texture2D = surface.chain.GetBuffer(0)?;
                self.device
                    .CreateRenderTargetView(&texture, None, Some(&mut surface.target))?;
                ensure!(surface.target.is_some(), "缺少 DX11 渲染目标");
                let rect = canvas
                    .viewport(width as usize, height as usize)
                    .unwrap_or_default()
                    .map(|v| v as u32);
                let view = [rect, [canvas.width as u32, canvas.height as u32, 0, 0]];
                self.context
                    .UpdateSubresource(&self.view, 0, None, view.as_ptr().cast(), 0, 0);
                self.context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: width as f32,
                    Height: height as f32,
                    MaxDepth: 1.,
                    ..Default::default()
                }]));
            }
        }
        Ok(())
    }

    /// 全屏三角形读取显存中的逻辑像素。Present 遵循游戏垂直同步选项。
    pub(super) fn present(
        &mut self,
        canvas: &Canvas,
        size: [u32; 2],
        vsync: bool,
        sample: Option<&mut crate::frame_profile::GpuSample>,
    ) -> Result<super::Presentation> {
        self.configure(canvas, size)?;
        let surface = self.surface.as_ref().unwrap();
        let ctx = &self.context;
        let start = sample.as_ref().map(|_| Instant::now());
        // SAFETY: 顶点由 SV_VertexID 生成。解除所有后缓冲和逻辑像素绑定后才允许下一次绘制及重配。
        unsafe {
            ctx.OMSetRenderTargets(Some(std::slice::from_ref(&surface.target)), None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            ctx.PSSetShader(&self.fragment, None);
            ctx.PSSetConstantBuffers(1, Some(&[Some(self.view.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(self.pixels.srv.clone())]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
            #[cfg(test)]
            if std::env::var_os("DNF_VERIFY_DX11_PRESENT").is_some() {
                self.verify_target(canvas, surface)?;
            }
            let submitted = start.map(|_| Instant::now());
            surface
                .chain
                .Present(u32::from(vsync), DXGI_PRESENT::default())
                .ok()?;
            if let (Some(s), Some(a), Some(b)) = (sample, start, submitted) {
                s.encode_ns = crate::frame_profile::nanos(b - a);
                s.swap_ns = crate::frame_profile::nanos(b.elapsed());
                s.vsync = vsync;
            }
        }
        Ok(super::Presentation::Complete)
    }

    /// 丢弃式交换链只能在 Present 前验证。逐行跳过驱动填充，对照完整窗口的颜色与缩放。
    #[cfg(test)]
    fn verify_target(&self, canvas: &Canvas, surface: &Surface) -> Result<()> {
        let [w, h] = surface.size.map(|v| v as usize);
        let mut logical = Canvas::new(canvas.width, canvas.height)?;
        self.readback(&mut logical)?;
        let mut expected = vec![0; w * h];
        logical.present(&mut expected, w, h);
        // SAFETY: 暂存纹理只修改用途与访问属性，尺寸和格式与后缓冲相同。先解除映射再报告差异。
        unsafe {
            let source: ID3D11Texture2D = surface.chain.GetBuffer(0)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            source.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut target = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut target))?;
            let target = target.context("缺少 DX11 后缓冲暂存")?;
            self.context.CopyResource(&target, &source);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&target, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let difference = expected.chunks_exact(w).enumerate().find_map(|(y, line)| {
                let row = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                let actual = std::slice::from_raw_parts(row.cast::<u32>(), w);
                line.iter()
                    .zip(actual)
                    .position(|(&a, &b)| a != b & 0xffffff)
                    .map(|x| (x, y, line[x], actual[x]))
            });
            self.context.Unmap(&target, 0);
            ensure!(difference.is_none(), "DX11 后缓冲像素不一致 {difference:?}");
        }
        Ok(())
    }

    /// 仅在诊断结束后复制一份逻辑像素到可读暂存。
    pub(super) fn readback(&self, canvas: &mut Canvas) -> Result<()> {
        let size = self.pixels.size / 2;
        ensure!(size == canvas.pixels.len() * 4, "DX11 读回尺寸不一致");
        let staging = buffer(
            &self.device,
            D3D11_BUFFER_DESC {
                ByteWidth: size as u32,
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            },
        )?;
        // SAFETY: 仅复制前半段逻辑像素，Map 成功到 Unmap 之间按暂存长度读取。
        unsafe {
            let range = D3D11_BOX {
                right: size as u32,
                bottom: 1,
                back: 1,
                ..Default::default()
            };
            self.context.CopySubresourceRegion(
                &staging,
                0,
                0,
                0,
                0,
                &self.pixels.buffer,
                0,
                Some(&range),
            );
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            std::ptr::copy_nonoverlapping(
                mapped.pData.cast::<u8>(),
                canvas.pixels.as_mut_ptr().cast(),
                size,
            );
            self.context.Unmap(&staging, 0);
        }
        Ok(())
    }
}
