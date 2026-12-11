use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Result, ensure};
use dnf_npk::{
    Archive,
    img::{Frame, Image},
};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Serialize)]
pub struct ScanError {
    npk: String,
    path: String,
    stage: &'static str,
    error: String,
}

#[derive(Serialize)]
struct PixelSample {
    path: String,
    entry_index: usize,
    frame: usize,
    empty: bool,
    stored_sha256: Option<String>,
    pixel_bytes: Option<usize>,
    pixel_sha256: Option<String>,
}

#[derive(Serialize)]
pub struct PackReport {
    path: String,
    bytes: u64,
    sha256: String,
    entries: usize,
    entries_sha256: String,
    images: usize,
    parsed_images: usize,
    frames: usize,
    metadata_sha256: String,
    frame_statistics: BTreeMap<String, usize>,
    unavailable_empty_payloads: BTreeMap<String, Vec<u32>>,
    pixel_samples: BTreeMap<String, PixelSample>,
}

#[derive(Serialize)]
pub struct ScanReport {
    schema_version: u32,
    packs: Vec<PackReport>,
    pub errors: Vec<ScanError>,
}

/// 只遍历普通文件和目录，跳过符号链接，避免循环或扫描到来源之外。
fn packs_in(directory: &Path, paths: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            packs_in(&entry.path(), paths)?;
        } else if kind.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("npk"))
        {
            paths.push(entry.path());
        }
    }
    Ok(())
}

/// 流式计算来源 NPK 的完整哈希，不把全部资源复制或同时载入内存。
fn file_hash(path: &Path) -> Result<String> {
    let mut input = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        let size = input.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hash.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// 生成帧头及派生偏移的规范摘要，供独立 Python 逐帧核对。
fn image_digest(image: &Image<'_>, raw: &[u8]) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(&raw[..32]);
    for (index, record) in image.frames().iter().enumerate() {
        let (start, length) = record.record_range();
        let (resolved, pixels) = image.resolve(index)?;
        hash.update(&raw[start..start + length]);
        if let Frame::Pixels(frame) = record
            && let Some(coordinates) = frame.payload_coordinates
        {
            for coordinate in coordinates {
                hash.update(coordinate.to_le_bytes());
            }
        }
        hash.update(pixels.body_offset.to_le_bytes());
        hash.update(pixels.stored_bytes.to_le_bytes());
        hash.update((resolved as u32).to_le_bytes());
        hash.update([u8::from(pixels.empty)]);
    }
    Ok(hash.finalize().into())
}

/// 累加普通帧及引用帧统计，并对每个包每种格式选择一个优先非空的像素样本。
fn record_image(
    report: &mut PackReport,
    path: &str,
    entry_index: usize,
    image: &Image<'_>,
) -> Result<()> {
    for (index, record) in image.frames().iter().enumerate() {
        let pixels = match record {
            Frame::Link { .. } => {
                *report
                    .frame_statistics
                    .entry(format!("v{}:link", image.version))
                    .or_default() += 1;
                *report
                    .frame_statistics
                    .entry("link_backward".into())
                    .or_default() += 1;
                continue;
            }
            Frame::Pixels(pixels) => pixels,
        };
        if pixels.empty {
            *report
                .frame_statistics
                .entry("empty_frames".into())
                .or_default() += 1;
        }
        if pixels.compression == 5 && u64::from(pixels.declared_bytes) != pixels.stored_bytes {
            *report
                .frame_statistics
                .entry("compression_5_declared_size_not_used".into())
                .or_default() += 1;
        }
        let category = format!(
            "v{}:color={}:compression={}",
            image.version, pixels.color, pixels.compression
        );
        *report.frame_statistics.entry(category.clone()).or_default() += 1;
        if report
            .pixel_samples
            .get(&category)
            .is_none_or(|s| s.empty && !pixels.empty)
        {
            let decoded = image.decode_frame(index)?;
            report.pixel_samples.insert(
                category,
                PixelSample {
                    path: path.into(),
                    entry_index,
                    frame: index,
                    empty: pixels.empty,
                    stored_sha256: image
                        .stored_pixels(index)?
                        .map(|data| format!("{:x}", Sha256::digest(data))),
                    pixel_bytes: decoded.as_ref().map(Vec::len),
                    pixel_sha256: decoded.map(|data| format!("{:x}", Sha256::digest(data))),
                },
            );
        }
    }
    if !image.unavailable_empty_payloads.is_empty() {
        report
            .unavailable_empty_payloads
            .insert(path.into(), image.unavailable_empty_payloads.clone());
    }
    Ok(())
}

/// 扫描一个包，摘要覆盖全部正文和每个成功 IMG 的全部帧元数据。
fn scan_pack(path: &Path, relative: String, errors: &mut Vec<ScanError>) -> Result<PackReport> {
    let mut archive = Archive::open(path)?;
    let mut report = PackReport {
        path: relative.clone(),
        bytes: archive.length(),
        sha256: file_hash(path)?,
        entries: archive.entries().len(),
        entries_sha256: String::new(),
        images: 0,
        parsed_images: 0,
        frames: 0,
        metadata_sha256: String::new(),
        frame_statistics: BTreeMap::new(),
        unavailable_empty_payloads: BTreeMap::new(),
        pixel_samples: BTreeMap::new(),
    };
    let mut entries_hash = Sha256::new();
    let mut metadata_hash = Sha256::new();
    for index in 0..archive.entries().len() {
        let raw = match archive.read_entry(index) {
            Ok(data) => data,
            Err(error) => {
                errors.push(ScanError {
                    npk: relative.clone(),
                    path: archive.entries()[index].path.clone(),
                    stage: "entry",
                    error: format!("{error:#}"),
                });
                continue;
            }
        };
        let entry = &archive.entries()[index];
        for value in [
            index as u32,
            entry.offset,
            entry.length,
            entry.name_bytes.len() as u32,
        ] {
            entries_hash.update(value.to_le_bytes());
        }
        entries_hash.update(&entry.name_bytes);
        entries_hash.update(Sha256::digest(&raw));
        if !entry.path.to_ascii_lowercase().ends_with(".img") {
            continue;
        }
        report.images += 1;
        match Image::parse(&raw) {
            Ok(image) => {
                report.parsed_images += 1;
                report.frames += image.frames().len();
                metadata_hash.update((index as u32).to_le_bytes());
                metadata_hash.update(image_digest(&image, &raw)?);
                if let Err(error) = record_image(&mut report, &entry.path, index, &image) {
                    errors.push(ScanError {
                        npk: relative.clone(),
                        path: entry.path.clone(),
                        stage: "pixels",
                        error: format!("{error:#}"),
                    });
                }
            }
            Err(error) => errors.push(ScanError {
                npk: relative.clone(),
                path: entry.path.clone(),
                stage: "img",
                error: format!("{error:#}"),
            }),
        }
    }
    report.entries_sha256 = format!("{:x}", entries_hash.finalize());
    report.metadata_sha256 = format!("{:x}", metadata_hash.finalize());
    Ok(report)
}

/// 遍历全部 NPK 并收集错误；扫描排序只为可重复验证，不代表客户端挂载优先级。
pub fn scan(root: &Path) -> Result<ScanReport> {
    ensure!(root.is_dir(), "scan requires an existing directory");
    let mut paths = Vec::new();
    packs_in(root, &mut paths)?;
    paths.sort_by_cached_key(|path| {
        path.strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    });
    let mut report = ScanReport {
        schema_version: 1,
        packs: Vec::new(),
        errors: Vec::new(),
    };
    for (index, path) in paths.iter().enumerate() {
        let relative = path
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        match scan_pack(path, relative.clone(), &mut report.errors) {
            Ok(pack) => report.packs.push(pack),
            Err(error) => report.errors.push(ScanError {
                npk: relative,
                path: String::new(),
                stage: "npk",
                error: format!("{error:#}"),
            }),
        }
        if (index + 1).is_multiple_of(50) {
            eprintln!("Scanned {}/{} NPK files", index + 1, paths.len());
        }
    }
    Ok(report)
}
