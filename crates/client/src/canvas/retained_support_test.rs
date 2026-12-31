impl Canvas {
    /// 按居中界面坐标回放最近一次提交的局部画面，其余像素清零，用于检查裁剪是否越界。
    pub(crate) fn replay_region(&mut self, [x, y, w, h]: [i32; 4]) {
        assert!(!self.recording);
        let frame = self.retained.take().expect("没有可回放的帧");
        let region = intersection(
            [x + self.ime_origin_x(), y, w, h],
            [0, 0, self.width as i32, self.height as i32],
        );
        let saved = (self.clip, self.outline_clip);
        self.pixels.fill(0);
        for command in &frame.previous {
            command.draw_region(self, region);
        }
        (self.clip, self.outline_clip) = saved;
        self.retained = Some(frame);
    }
}

impl Canvas {
    /// 对同一批未提交的绘制指令分别执行逐块比较和指令复用，逐块检查结果。
    pub(crate) fn check_tile_comparisons(&mut self) -> [u128; 2] {
        let f = self.retained.as_mut().unwrap();
        let start = std::time::Instant::now();
        for (i, tile) in f.tiles.iter().enumerate() {
            let previous = &f.previous_tiles[i];
            f.dirty[i] = f.previous.is_empty()
                || tile.len() != previous.len()
                || tile
                    .iter()
                    .zip(previous)
                    .any(|(&a, &b)| f.current[a] != f.previous[b]);
        }
        let direct = start.elapsed();
        let expected = f.dirty.clone();
        let start = std::time::Instant::now();
        f.compare_tiles();
        let reused = start.elapsed();
        assert_eq!(f.dirty, expected);
        [direct.as_nanos(), reused.as_nanos()]
    }

    /// 取真实场景中指定锚点的加法附层，变化底色后对比原绘制与缓存重绘。
    pub(crate) fn check_additive_layers(&self, anchor: [i32; 2]) {
        let Some(frame) = &self.retained else { return };
        let commands = frame
            .previous
            .windows(2)
            .find(|p| p.iter().all(|c| c.additive_anchor() == Some(anchor)))
            .expect("missing adjacent additive layers");
        let mut separate = Canvas::new(self.width, self.height).unwrap();
        let mut cached = Canvas::new(self.width, self.height).unwrap();
        let mut times = [std::time::Duration::ZERO; 2];
        for n in 0..40 {
            // 80 毫秒一帧，按每 16 毫秒重绘一次模拟重新取样及复用成本。
            for (i, canvas) in [&mut separate, &mut cached].into_iter().enumerate() {
                if n % 5 == 0 {
                    let mut f = Frame::new(self.width, self.height);
                    f.disable_additive = i == 0;
                    f.reference = None;
                    canvas.retained = Some(f);
                }
                let start = std::time::Instant::now();
                canvas.begin_frame();
                canvas.clip(None);
                canvas.clear(0x325674 + n);
                for c in commands {
                    canvas.clip(c.clip);
                    c.operation.draw(canvas);
                }
                canvas.finish_frame();
                times[i] += start.elapsed();
            }
            assert!(separate.pixels == cached.pixels, "additive draw {n}");
        }
        assert!(separate.retained.unwrap().additive.is_empty());
        assert_eq!(cached.retained.unwrap().additive.len(), 1);
        eprintln!("additive {anchor:?} 40 draws separate / combined {times:?}");
    }
}

impl Frame {
    /// 在相同的脏区、绘制顺序和缓存下比对 GPU 和软件结果。
    fn compare_gpu(&mut self, canvas: &mut Canvas) {
        if canvas.gpu_recording {
            let mut gpu = self.gpu.take().unwrap_or_else(|| {
                Box::new(super::gpu::TestDevice::new(canvas).expect("初始化测试 GPU"))
            });
            gpu.compare(self, canvas).expect("GPU 与软件像素对照");
            self.gpu = Some(gpu);
        }
    }
}

impl Frame {
    /// 用零预算复现逐条绘制，和启用加色缓存的结果逐像素比较。
    fn apply_additive_limit(&self, budget: &mut usize) {
        if self.disable_additive {
            *budget = 0;
        }
    }
}
