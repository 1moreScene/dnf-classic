impl Canvas {
    /// 离屏对照只切换触控图像采样，保留两帧一致的物理字号和文字合成顺序。
    pub(crate) fn set_native_controls_for_test(&mut self, enabled: bool) {
        self.text_layer.logical_controls = !enabled;
    }

    /// 保存最终物理视口，供离屏截图对照。
    pub(crate) fn save_physical(&self, path: &std::path::Path) -> anyhow::Result<()> {
        self.physical_frame()?.save(path)
    }

    /// 在离屏测试中复现移动端物理像素中心取样与预乘字形合成。
    fn physical_frame(&self) -> anyhow::Result<Canvas> {
        let [w, h] = self.text_layer.size;
        let mut result = Canvas::new(w, h)?;
        let words = self.text_pixels();
        for y in 0..h {
            let (t, b, v) = axis(y, self.height, h);
            for x in 0..w {
                let (l, r, u) = axis(x, self.width, w);
                let row = words[(y / SIDE) * w.div_ceil(SIDE) + x / SIDE] as usize;
                let fg = if row > 0 {
                    words[row * ROW + y % SIDE * SIDE + x % SIDE].to_le_bytes()
                } else {
                    [0; 4]
                };
                let mut rgb = 0;
                for (i, shift) in [16, 8, 0].into_iter().enumerate() {
                    let channel = |x: usize, y: usize| {
                        ((self.pixels[y * self.width + x] >> shift) & 255u32) as f32
                    };
                    let horizontal = |y| channel(l, y) * (1. - u) + channel(r, y) * u;
                    let bg = horizontal(t) * (1. - v) + horizontal(b) * v;
                    rgb |=
                        ((fg[i] as f32 + bg * (1. - fg[3] as f32 / 255.)).round() as u32) << shift;
                }
                result.pixels[y * w + x] = rgb;
            }
        }
        Ok(result)
    }
}
