//! OHAudio 只负责设备时钟和缓冲区。音频资源、混音、预混队列与重采样均走公共实现。
use super::{Resampler, mobile_blocks};
use anyhow::{Result, ensure};
use std::{cell::UnsafeCell, ffi::c_void, ptr::null_mut};

type Handle = *mut c_void;
type Callback = unsafe extern "C" fn(Handle, Handle, Handle, i32) -> i32;

// native_audiostream_base.h、native_audiostreambuilder.h、native_audiorenderer.h，API 12。
const AUDIOSTREAM_TYPE_RENDERER: i32 = 1;
const AUDIOSTREAM_SAMPLE_S16LE: i32 = 1;
const AUDIOSTREAM_USAGE_GAME: i32 = 11;
const RATE: u32 = 48_000;
#[link(name = "ohaudio")]
unsafe extern "C" {
    fn OH_AudioStreamBuilder_Create(builder: *mut Handle, kind: i32) -> i32;
    fn OH_AudioStreamBuilder_Destroy(builder: Handle) -> i32;
    fn OH_AudioStreamBuilder_SetSamplingRate(builder: Handle, rate: i32) -> i32;
    fn OH_AudioStreamBuilder_SetChannelCount(builder: Handle, channels: i32) -> i32;
    fn OH_AudioStreamBuilder_SetSampleFormat(builder: Handle, format: i32) -> i32;
    fn OH_AudioStreamBuilder_SetRendererInfo(builder: Handle, usage: i32) -> i32;
    fn OH_AudioStreamBuilder_SetRendererWriteDataCallback(
        builder: Handle,
        callback: Callback,
        data: Handle,
    ) -> i32;
    fn OH_AudioStreamBuilder_GenerateRenderer(builder: Handle, renderer: *mut Handle) -> i32;
    fn OH_AudioRenderer_GetFrameSizeInCallback(renderer: Handle, frames: *mut i32) -> i32;
    fn OH_AudioRenderer_Start(renderer: Handle) -> i32;
    fn OH_AudioRenderer_Pause(renderer: Handle) -> i32;
    fn OH_AudioRenderer_Stop(renderer: Handle) -> i32;
    fn OH_AudioRenderer_Release(renderer: Handle) -> i32;
}

pub(super) struct Stream {
    renderer: Handle,
    source: Box<UnsafeCell<Option<Resampler>>>,
}

impl Stream {
    /// 前后台切换只暂停设备回调，保留已混音的队列及音乐读取位置。
    pub(super) fn set_active(&self, active: bool) -> bool {
        // SAFETY: 只在设备所有者线程切换状态，回调独占的数据不在此处访问。
        unsafe {
            if active {
                OH_AudioRenderer_Start(self.renderer) == 0
            } else {
                OH_AudioRenderer_Pause(self.renderer) == 0
            }
        }
    }

    /// 在启动前取得设备实际回调帧数，按与 iOS 相同的规则确定预混深度。
    pub(super) fn open() -> Result<(Self, usize, u32)> {
        let mut stream = Self {
            renderer: null_mut(),
            source: Box::default(),
        };
        let mut builder = null_mut();
        let mut frames = 0;
        // SAFETY: builder 只在本线程使用；回调数据地址固定，直到 Release 返回。
        unsafe {
            ensure!(
                OH_AudioStreamBuilder_Create(&mut builder, AUDIOSTREAM_TYPE_RENDERER) == 0,
                "OHAudio 创建失败"
            );
            let ok = OH_AudioStreamBuilder_SetSamplingRate(builder, RATE as i32) == 0
                && OH_AudioStreamBuilder_SetChannelCount(builder, 2) == 0
                && OH_AudioStreamBuilder_SetSampleFormat(builder, AUDIOSTREAM_SAMPLE_S16LE) == 0
                && OH_AudioStreamBuilder_SetRendererInfo(builder, AUDIOSTREAM_USAGE_GAME) == 0
                && OH_AudioStreamBuilder_SetRendererWriteDataCallback(
                    builder,
                    write,
                    stream.source.get().cast(),
                ) == 0
                && OH_AudioStreamBuilder_GenerateRenderer(builder, &mut stream.renderer) == 0;
            OH_AudioStreamBuilder_Destroy(builder);
            ensure!(ok && !stream.renderer.is_null(), "OHAudio 配置失败");
            ensure!(
                OH_AudioRenderer_GetFrameSizeInCallback(stream.renderer, &mut frames) == 0
                    && frames > 0,
                "OHAudio 回调尺寸无效"
            );
        }
        Ok((stream, mobile_blocks(frames as usize, RATE), RATE))
    }

    /// 预混完成后再允许设备回调独占重采样器。
    pub(super) fn start(mut self, source: Resampler) -> Result<Self> {
        *self.source.get_mut() = Some(source);
        // SAFETY: 已成功创建渲染器，并且数据地址不随 Stream 移动。
        ensure!(
            unsafe { OH_AudioRenderer_Start(self.renderer) } == 0,
            "OHAudio 启动失败"
        );
        Ok(self)
    }
}

impl Drop for Stream {
    /// 在释放回调数据和预混队列前同步停止渲染器。
    fn drop(&mut self) {
        if !self.renderer.is_null() {
            // SAFETY: 每个 renderer 只有一个所有者。
            unsafe {
                OH_AudioRenderer_Stop(self.renderer);
                OH_AudioRenderer_Release(self.renderer);
            }
        }
    }
}

/// 原生串行写回调按字节传入双声道 S16 缓冲区，不在音频线程读取文件或等待混音。
unsafe extern "C" fn write(_: Handle, data: Handle, output: Handle, bytes: i32) -> i32 {
    if output.is_null() || bytes <= 0 || bytes % 4 != 0 || data.is_null() {
        return -1;
    }
    // SAFETY: OHAudio 在 Start 到 Release 之间串行调用，缓冲区在本次调用内可写。
    let Some(source) = (unsafe { &mut *data.cast::<Option<Resampler>>() }) else {
        return -1;
    };
    let samples = unsafe { std::slice::from_raw_parts_mut(output.cast::<u8>(), bytes as usize) };
    let mut peak = 0.0_f32;
    for frame in samples.chunks_exact_mut(4) {
        let [left, right] = source.read(RATE.into());
        peak = peak.max(left.abs()).max(right.abs());
        frame[..2].copy_from_slice(&((left * 32768.) as i16).to_le_bytes());
        frame[2..].copy_from_slice(&((right * 32768.) as i16).to_le_bytes());
    }
    source.record(samples.len() / 4, peak);
    0
}
