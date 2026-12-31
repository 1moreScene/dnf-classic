pub(super) use tests::TestDevice;

/// 离屏基准直接统计本帧实际写入的原图、指令和索引字节，未调度时不计上一帧。
pub(crate) struct ProfileDevice(TestDevice);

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

/// 只输出本批确实发生过的纹理上传。
fn trace_upload(b: &batch::Batch) {
    if !b.uploads.is_empty() && std::env::var_os("DNF_TRACE_UPLOAD").is_some() {
        eprintln!("upload {} {}", b.base, b.uploads.len());
    }
}
