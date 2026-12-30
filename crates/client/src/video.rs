//! 原客户端单视频流 AVI。按容器时钟逐帧推进，仅保留压缩数据、两幅参考图像和当前显示帧。
mod mpeg;
mod vlc;

use crate::assets::Sprite;
use anyhow::{Context, Result, ensure};
use mpeg::Picture;
use std::{ops::Range, sync::Arc};

struct Chunk<'a> {
    tag: &'a [u8],
    data: &'a [u8],
    offset: usize,
}

/// RIFF 子块长度不包含对齐字节。所有取数都受各自父块约束。
fn chunk(bytes: &[u8], start: usize) -> Result<Chunk<'_>> {
    let header = bytes.get(start..).context("AVI 块越界")?;
    let length = number(header, 4)? as usize;
    let data = header
        .get(8..)
        .and_then(|s| s.get(..length))
        .context("AVI 块截断")?;
    Ok(Chunk {
        tag: &header[..4],
        data,
        offset: start + 8,
    })
}

/// 读取 AVI 头中的小端 DWORD。
fn number(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        data.get(at..at + 4).context("AVI 头截断")?.try_into()?,
    ))
}

impl<'a> Chunk<'a> {
    /// 枚举当前 RIFF 或 LIST 的直接子块，不扫描填充区、索引或文件尾部。
    fn children(&self) -> impl Iterator<Item = Result<Self>> + '_ {
        let mut pos = 4;
        std::iter::from_fn(move || {
            if pos >= self.data.len() {
                return None;
            }
            let result = chunk(self.data, pos);
            pos = self.data.len();
            Some(result.map(|mut child| {
                pos = child.offset + child.data.len().next_multiple_of(2);
                child.offset += self.offset;
                child
            }))
        })
    }

    /// 只按直接子块的类型和 LIST 名选择流。
    fn find(&self, tag: &[u8; 4], name: &[u8]) -> Result<Self> {
        for child in self.children() {
            let child = child?;
            if child.tag == tag && child.data.starts_with(name) {
                return Ok(child);
            }
        }
        anyhow::bail!("缺少 AVI 块 {:?} {:?}", tag, name)
    }
}

#[derive(Clone)]
pub(crate) struct Video {
    bytes: Arc<Vec<u8>>,
    frames: Arc<Vec<Range<usize>>>,
    size: [usize; 2],
    scale: u32,
    rate: u32,
    next: usize,
    front: Picture,
    back: Picture,
    display: Option<Sprite>,
}

impl std::fmt::Debug for Video {
    /// 窗口调试输出仅保留尺寸和帧号。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Video")
            .field("size", &self.size)
            .field("frames", &self.frames.len())
            .field("next", &self.next)
            .finish()
    }
}

impl Video {
    /// avih 和 strh 共同限定本版 240×120、MPEG/MPG1 的无声视频。
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        let riff = chunk(&bytes, 0)?;
        ensure!(
            riff.tag == b"RIFF" && riff.data.starts_with(b"AVI "),
            "非 AVI 视频"
        );
        let header = riff.find(b"LIST", b"hdrl")?;
        let avi = header.find(b"avih", b"")?.data;
        let size = [number(avi, 32)? as usize, number(avi, 36)? as usize];
        ensure!(
            number(avi, 24)? == 1 && size == [240, 120],
            "不支持的 AVI 规格"
        );
        let stream = header.find(b"LIST", b"strl")?.find(b"strh", b"vids")?.data;
        ensure!(
            matches!(stream.get(4..8), Some(b"MPEG" | b"MPG1")),
            "未知 AVI 编码"
        );
        let scale = number(stream, 20)?;
        let rate = number(stream, 24)?;
        ensure!(scale > 0 && rate > 0, "无效 AVI 帧率");
        let mut frames = Vec::new();
        for packet in riff.find(b"LIST", b"movi")?.children() {
            let packet = packet?;
            if packet.tag == b"00dc" {
                frames.push(packet.offset..packet.offset + packet.data.len());
            }
        }
        ensure!(
            !frames.is_empty()
                && frames.len() == number(avi, 16)? as usize
                && frames.len() == number(stream, 32)? as usize,
            "AVI 帧数不符"
        );
        let front = Picture::new(size[0], size[1]);
        let mut video = Self {
            bytes: Arc::new(bytes),
            frames: Arc::new(frames),
            size,
            scale,
            rate,
            next: 0,
            back: front.clone(),
            front,
            display: None,
        };
        video.seek(0)?;
        Ok(video)
    }

    /// 当前帧跨场景重建共享。不可在已有纹理的原地址改写像素。
    pub fn sprite(&self) -> &Sprite {
        self.display.as_ref().expect("打开视频时已解码首帧")
    }

    /// 跨越图像组时直接从最近的序列头解码，避免切后台后一次性补放整段。
    pub fn seek(&mut self, elapsed_ms: u64) -> Result<bool> {
        let index =
            elapsed_ms.saturating_mul(u64::from(self.rate)) / (1000 * u64::from(self.scale));
        if index >= self.frames.len() as u64 {
            return Ok(false);
        }
        let index = index as usize;
        if self.next == index + 1 {
            return Ok(true);
        }
        if index < self.next {
            self.next = 0;
        }
        if index > self.next
            && let Some(key) = (self.next + 1..=index)
                .rev()
                .find(|&n| self.bytes[self.frames[n].clone()].starts_with(&[0, 0, 1, 0xb3]))
        {
            self.next = key;
        }
        let [width, height] = self.size;
        while self.next <= index {
            let packet = &self.bytes[self.frames[self.next].clone()];
            ensure!(
                self.next != 0 || packet.starts_with(&[0, 0, 1, 0xb3]),
                "AVI 缺少首个序列头"
            );
            self.back
                .decode(&self.front, packet, width, height)
                .with_context(|| format!("MPEG 帧 {}", self.next))?;
            std::mem::swap(&mut self.front, &mut self.back);
            self.next += 1;
        }
        self.display = Some(Sprite {
            width,
            height,
            canvas: [width as i32, height as i32],
            trim: [0; 2],
            pixels: Arc::new(self.front.rgba(width, height)),
            additive: Default::default(),
            raster: Default::default(),
        });
        Ok(true)
    }
}

/// 真实 AVI 的时基、跨组定位、回放、越界以及截断输入共用客户端解码路径。
#[test]
fn class_change_video_clock() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Video");
    let bytes = std::fs::read(root.join("ClassChange1.avi"))?;
    let mut video = Video::open(bytes.clone())?;
    let first = video.sprite().pixels.clone();
    assert!(video.seek(33)? && Arc::ptr_eq(&first, &video.sprite().pixels));
    assert!(video.seek(34)? && !Arc::ptr_eq(&first, &video.sprite().pixels));
    let mut jumped = video.clone();
    for step in 2..=60 {
        assert!(video.seek(step * 1001 / 30 + 1)?);
    }
    assert!(jumped.seek(2003)?);
    assert_eq!(video.sprite().pixels, jumped.sprite().pixels);
    assert_ne!(*first, *jumped.sprite().pixels);
    let end =
        (video.frames.len() as u64 * 1000 * u64::from(video.scale)).div_ceil(video.rate.into());
    assert!(video.seek(end - 1)?);
    assert!(!video.seek(end)?);
    assert!(video.seek(0)?);
    assert_eq!(*first, *video.sprite().pixels);
    let mut corrupt = bytes;
    let first_packet = video.frames[0].clone();
    corrupt[first_packet.clone()].fill(0);
    assert!(Video::open(corrupt.clone()).is_err());
    corrupt.truncate(first_packet.start);
    assert!(Video::open(corrupt).is_err());
    Ok(())
}

/// 按 AVI 时基逐帧读取清单内的所有原片，包含 RIFF 后有额外字节的文件。
#[test]
#[ignore = "完整解码 23 段转职视频"]
fn class_change_video_all_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("class-change-videos.json"))?)?;
    let files = manifest["files"].as_array().context("转职视频清单")?;
    assert_eq!(files.len(), 23);
    let mut total = 0;
    for entry in files {
        let mut video = Video::open(crate::assets::checked(&root, entry, "path")?)?;
        let frame_time = 1000 * u64::from(video.scale);
        let rate = u64::from(video.rate);
        for n in 0..video.frames.len() {
            assert!(video.seek((n as u64 * frame_time).div_ceil(rate))?);
            assert_eq!(video.next, n + 1);
            total += 1;
        }
        assert!(!video.seek((video.frames.len() as u64 * frame_time).div_ceil(rate))?);
    }
    assert_eq!(total, 15054);
    Ok(())
}
