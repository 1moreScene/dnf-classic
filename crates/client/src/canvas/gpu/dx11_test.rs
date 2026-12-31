impl Dx11 {
    /// 丢弃式交换链只能在 Present 前验证。逐行跳过驱动填充，对照完整窗口的颜色与缩放。
    fn verify_target(&self, canvas: &Canvas, surface: &Surface) -> Result<()> {
        if std::env::var_os("DNF_VERIFY_DX11_PRESENT").is_none() {
            return Ok(());
        }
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
}
