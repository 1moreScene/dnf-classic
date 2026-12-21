//! 非垂直同步窗口用共享 BGRA 纹理交给 Core Animation，避免主线程等待 nextDrawable。
use anyhow::{Context, Result};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString};
use objc2_io_surface::{
    IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceBytesPerRow, kIOSurfaceHeight,
    kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_metal::{
    MTLDevice, MTLPixelFormat, MTLStorageMode, MTLTextureDescriptor, MTLTextureType,
    MTLTextureUsage,
};
use objc2_quartz_core::{CAAutoresizingMask, CALayer, CATransaction, kCAFilterNearest};
use std::time::{Duration, Instant};
use wgpu::{Device, Texture, hal::api::Metal};

/// 仅在视口整数倍铺满客户区时由系统最近邻放大，留边及非整数缩放继续按物理像素绘制。
pub(super) fn texture_size(canvas: &super::Canvas, [width, height]: [u32; 2]) -> [u32; 2] {
    let (w, h) = (canvas.width as u32, canvas.height as u32);
    if width.is_multiple_of(w) && height.is_multiple_of(h) && width / w == height / h {
        [w, h]
    } else {
        [width, height]
    }
}

struct Image {
    texture: Texture,
    storage: CFRetained<IOSurfaceRef>,
}

impl Image {
    /// 同一块存储同时用作 Metal 颜色附件和 CALayer 内容，整个提交过程不映射 CPU 地址。
    fn new(device: &Device, width: u32, height: u32) -> Result<Self> {
        // SAFETY: 使用系统公开的静态键，所有属性均为单平面 BGRA8 图像的整数参数。
        let keys = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfaceBytesPerRow,
                kIOSurfacePixelFormat,
            ]
        };
        let stride = IOSurfaceRef::align_property(keys[3], width as usize * 4);
        let properties = CFDictionary::<CFString, CFNumber>::from_slices(
            &keys,
            &[
                &CFNumber::new_i64(width.into()),
                &CFNumber::new_i64(height.into()),
                &CFNumber::new_i32(4),
                &CFNumber::new_i64(stride as i64),
                &CFNumber::new_i32(i32::from_be_bytes(*b"BGRA")),
            ],
        );
        // SAFETY: 字典由有效的 CFString 和 CFNumber 构造，属性在调用期间保持存活。
        let storage =
            unsafe { IOSurfaceRef::new(properties.as_opaque()) }.context("创建 IOSurface")?;
        // SAFETY: 尺寸来自合法交换链，不使用数组、压缩格式、多重采样或多级纹理。
        let desc = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                width as usize,
                height as usize,
                false,
            )
        };
        desc.setStorageMode(MTLStorageMode::Shared);
        desc.setUsage(MTLTextureUsage::RenderTarget);
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        // SAFETY: 仅通过 wgpu 当前设备创建同尺寸、同格式的全新二维纹理，交给 wgpu 独占写入。
        let raw = unsafe {
            let hal = device.as_hal::<Metal>().context("当前设备不是 Metal")?;
            let native = hal
                .raw_device()
                .newTextureWithDescriptor_iosurface_plane(&desc, &storage, 0)
                .context("Metal 设备不支持共享 BGRA 纹理")?;
            wgpu::hal::metal::Device::texture_from_raw(
                native,
                format,
                MTLTextureType::Type2D,
                1,
                1,
                extent.into(),
                None,
            )
        };
        let desc = wgpu::TextureDescriptor {
            label: Some("Canvas::IOSurface"),
            size: extent,
            format,
            dimension: wgpu::TextureDimension::D2,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            view_formats: &[],
        };
        // SAFETY: 描述与上述 Metal 纹理完全相同，首次写入前丢弃内容，呈现通道始终完整清屏。
        let texture = unsafe {
            device.create_texture_from_hal::<Metal>(raw, &desc, wgpu::TextureUses::UNINITIALIZED)
        };
        Ok(Self { texture, storage })
    }
}

pub(super) struct SharedLayer {
    layer: Retained<CALayer>,
    images: Vec<Image>,
    current: Option<usize>,
    pending: std::collections::VecDeque<(usize, wgpu::SubmissionIndex)>,
}

impl SharedLayer {
    /// 只在主线程安装独立子图层。对不支持共享纹理的设备保留常规交换链。
    pub(super) fn new(
        surface: &wgpu::Surface<'_>,
        device: &Device,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let images = vec![
            Image::new(device, width, height)?,
            Image::new(device, width, height)?,
        ];
        // SAFETY: 只在主线程借用所属图层添加子图层，不接管交换链或原生窗口所有权。
        let metal = unsafe { surface.as_hal::<Metal>() }.context("缺少 Metal 表面")?;
        let parent = metal.render_layer().lock();
        let layer = CALayer::new();
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        layer.setFrame(parent.bounds());
        layer.setAutoresizingMask(
            CAAutoresizingMask::LayerWidthSizable | CAAutoresizingMask::LayerHeightSizable,
        );
        // SAFETY: QuartzCore 的滤镜常量在整个进程存活期内有效。
        layer.setMagnificationFilter(unsafe { kCAFilterNearest });
        layer.setOpaque(true);
        parent.addSublayer(&layer);
        CATransaction::commit();
        Ok(Self {
            layer,
            images,
            current: None,
            pending: std::collections::VecDeque::with_capacity(super::MAX_IN_FLIGHT),
        })
    }

    /// 返回实际颜色附件的尺寸，供最终着色器计算视口。
    pub(super) fn size(&self) -> [u32; 2] {
        let size = self.images[0].texture.size();
        [size.width, size.height]
    }

    /// 当前图层和窗口服务器仍在读取的纹理都不能重写。大窗口保留基本的轮换空间。
    pub(super) fn acquire(&mut self, device: &Device) -> Result<Option<(usize, Texture)>> {
        let index = self.images.iter().enumerate().position(|(i, image)| {
            self.current != Some(i)
                && !self.pending.iter().any(|(n, _)| *n == i)
                && !image.storage.is_in_use()
        });
        // M3 教学首房四张纹理偶尔全部占用。按实际占用扩至八张，较大附件限制额外内存。
        let limit = (10 * 1024 * 1024 / self.images[0].storage.alloc_size()).clamp(4, 8);
        let index = match index {
            Some(i) => i,
            None if self.images.len() < limit => {
                let size = self.images[0].texture.size();
                self.images
                    .push(Image::new(device, size.width, size.height)?);
                self.images.len() - 1
            }
            None => return Ok(None),
        };
        Ok(Some((index, self.images[index].texture.clone())))
    }

    /// 先排入下一张共享纹理，再按队列序号等待上一张。两次提交不共用颜色附件。
    pub(super) fn defer(&mut self, index: usize, submitted: wgpu::SubmissionIndex) {
        debug_assert!(self.pending.len() < super::MAX_IN_FLIGHT);
        self.pending.push_back((index, submitted));
    }

    /// 在主线程完成呈现。交换耗时只记录实际等待与图层提交，帧率按提交返回时刻统计。
    pub(super) fn complete(&mut self, device: &Device) -> Result<(Instant, Duration)> {
        let (index, submitted) = self
            .pending
            .pop_front()
            .context("没有待交付的 Metal 纹理")?;
        let start = Instant::now();
        self.present(device, index, submitted)?;
        let end = Instant::now();
        Ok((end, end - start))
    }

    /// 仅帧计时截图结束后读回刚交给系统的真实颜色附件，包含着色器留边和 BGRA 通道顺序。
    pub(super) fn verify(&self, renderer: &super::Renderer, canvas: &super::Canvas) -> Result<()> {
        let image = &self.images[self.current.context("没有已提交的 Metal 纹理")?];
        let [width, height] = self.size();
        let pitch = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let size = u64::from(pitch) * u64::from(height);
        let dst = super::buffer(
            &renderer.device,
            size,
            wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        );
        let mut encoder = renderer.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            image.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &dst,
                layout: wgpu::TexelCopyBufferLayout {
                    bytes_per_row: Some(pitch),
                    ..Default::default()
                },
            },
            image.texture.size(),
        );
        renderer.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        dst.map_async(wgpu::MapMode::Read, .., move |status| {
            let _ = tx.send(status);
        });
        renderer.device.poll(wgpu::PollType::wait_indefinitely())?;
        rx.recv()??;
        let (w, h) = (width as usize, height as usize);
        let mut expected = vec![0; w * h];
        canvas.present(&mut expected, w, h);
        {
            let data = dst.get_mapped_range(..)?;
            for (y, row) in data.chunks_exact(pitch as usize).enumerate() {
                let actual: &[u32] = bytemuck::cast_slice(&row[..w * 4]);
                if let Some(x) = actual
                    .iter()
                    .zip(&expected[y * w..])
                    .position(|(&a, &b)| a != (b | 0xff000000))
                {
                    anyhow::bail!("Metal 共享纹理像素不一致 ({x}, {y})");
                }
            }
        }
        dst.unmap();
        renderer.check()?;
        eprintln!("IOSurface verified={width}x{height}");
        Ok(())
    }

    /// 等待本帧完整写入后交付图层。已提交的 IOSurface 由 Core Animation 持有。
    pub(super) fn present(
        &mut self,
        device: &Device,
        index: usize,
        submitted: wgpu::SubmissionIndex,
    ) -> Result<()> {
        device.poll(wgpu::PollType::Wait {
            submission_index: Some(submitted),
            timeout: None,
        })?;
        let storage = &*self.images[index].storage;
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        // SAFETY: IOSurfaceRef 与 IOSurface 对象桥接，属于 CALayer 允许的内容类型。
        unsafe {
            let object = &*std::ptr::from_ref(storage).cast::<AnyObject>();
            self.layer.setContents(Some(object));
        }
        CATransaction::commit();
        self.current = Some(index);
        Ok(())
    }
}

impl Drop for SharedLayer {
    /// 切换垂直同步、尺寸或后端时撤下旧画面，避免遮挡后续交换链内容。
    fn drop(&mut self) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.layer.removeFromSuperlayer();
        CATransaction::commit();
    }
}

/// 完整整数倍交给 Core Animation，其余视口必须按物理尺寸绘制并保留边界。
#[test]
fn metal_texture_extent() {
    let canvas = super::Canvas::new(640, 480).unwrap();
    for size in [[640, 480], [1280, 960], [1920, 1440]] {
        assert_eq!(texture_size(&canvas, size), [640, 480]);
    }
    for size in [
        [800, 600],
        [1280, 961],
        [2560, 1664],
        [1280, 480],
        [320, 240],
    ] {
        assert_eq!(texture_size(&canvas, size), size);
    }
}
