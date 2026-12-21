//! 可选真实窗口帧计时；只在成功执行 surface present 后计数，保留逐帧原始耗时。
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    fs::{File, OpenOptions},
    io::BufWriter,
    path::PathBuf,
    time::{Duration, Instant},
};

/// 窗口线程在各个图形 API 阶段经过的时间，包含驱动和等待，不代表 GPU 指令耗时。
#[derive(Default, Serialize)]
pub(crate) struct GpuSample {
    pub acquire_ns: u64,
    pub encode_ns: u64,
    pub submit_ns: u64,
    pub swap_ns: u64,
    pub copy: bool,
    pub vsync: bool,
    pub overlap: bool,
}

#[derive(Serialize)]
pub(crate) struct FrameSample {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<GpuSample>,
    pub previous_wait_ns: u64,
    pub update_ns: u64,
    pub render_ns: u64,
    pub present_ns: u64,
    pub frame_work_ns: u64,
    pub elapsed_wall_ns: u64,
    pub controls: usize,
    pub drawn: usize,
    pub surface: [u32; 2],
    pub scene_elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processor: Option<u32>,
    pub item_info: bool,
    pub skill_info: bool,
    pub draw_cache: [usize; 3],
    pub present_damage: [usize; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay: Option<String>,
}
pub(crate) struct FrameProfile {
    requested: usize,
    samples: Vec<FrameSample>,
    first_start: Option<Instant>,
    first_start_unix_ns: Option<u64>,
    last_end: Option<Instant>,
    output: File,
}
/// 将真实单调时钟时长保存为纳秒，不使用游戏模拟时间或预设刷新率。
pub(crate) fn nanos(value: Duration) -> u64 {
    value.as_nanos().min(u128::from(u64::MAX)) as u64
}
impl FrameProfile {
    /// 只有同时给出输出路径及正整数帧数才开启，已有结果不会被覆盖。
    pub fn from_environment() -> Result<Option<Self>> {
        let output = std::env::var_os("DNF_FRAME_PROFILE");
        let frames = std::env::var_os("DNF_FRAME_PROFILE_FRAMES");
        if output.is_none() && frames.is_none() {
            return Ok(None);
        }
        let output = PathBuf::from(output.context("DNF_FRAME_PROFILE missing")?);
        let requested: usize = frames
            .context("DNF_FRAME_PROFILE_FRAMES missing")?
            .to_str()
            .context("invalid frame count encoding")?
            .parse()?;
        ensure!(requested > 0, "frame profile count must be positive");
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output)?;
        Ok(Some(Self {
            requested,
            samples: Vec::new(),
            first_start: None,
            first_start_unix_ns: None,
            last_end: None,
            output,
        }))
    }
    /// 保留每次提交相对首帧起点的时间，供离线复算含事件循环等待的帧率。
    pub fn elapsed_ns(&self, start: Instant, end: Instant) -> u64 {
        nanos(end.duration_since(self.first_start.unwrap_or(start)))
    }
    /// 窗口提交返回成功后记录完整更新、绘制及提交，等待事件循环的时间由总墙钟统计包含。
    pub fn record(&mut self, start: Instant, end: Instant, sample: FrameSample) {
        if self.first_start.is_none() {
            self.first_start_unix_ns = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|now| now.checked_sub(end.duration_since(start)))
                .map(nanos);
        }
        self.first_start.get_or_insert(start);
        self.last_end = Some(end);
        self.samples.push(sample);
    }
    /// 仅在真实成功提交数达到请求数量时结束验证，不以时间推算或补造帧数。
    pub fn complete(&self) -> bool {
        self.samples.len() >= self.requested
    }
    /// 最后一帧使用同步提交，避免采样结束后额外推进一次控制器和动画时钟。
    pub fn has_next(&self, pending: usize) -> bool {
        self.samples.len() + pending + 1 < self.requested
    }
    /// 写出全部样本与含事件循环等待的帧率；该指标不是显示器实际扫描输出的刷新率。
    pub fn finish(self) -> Result<()> {
        let elapsed = self
            .first_start
            .zip(self.last_end)
            .map(|(start, end)| end.duration_since(start))
            .unwrap_or_default();
        let report = serde_json::json!({"schema_version":1,"metric":"successful_window_present_calls_per_wall_second",
            "includes":["scene_advance","controller_update","full_scene_render","canvas_present","surface_present","event_loop_wait"],
            "excludes":["process_startup","asset_loading_before_first_redraw"],"display_scanout_measured":false,
            "requested_frames":self.requested,"presented_frames":self.samples.len(),"completed":self.complete(),
            "elapsed_wall_ns":nanos(elapsed),"present_fps":if elapsed.is_zero(){0.0}else{self.samples.len() as f64/elapsed.as_secs_f64()},"frames":self.samples});
        let mut report = report;
        report["first_start_unix_ns"] = self.first_start_unix_ns.into();
        serde_json::to_writer_pretty(BufWriter::new(self.output), &report)?;
        Ok(())
    }
}
