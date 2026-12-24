//! 供逻辑端读取主体首帧的几何信息。使用客户端已重封的 IMG，不解压像素。
use crate::passive_object::visibility::FrameBounds;
use anyhow::{Context, Result, ensure};
use dnf_npk::{Archive as Package, img::Image, normalize_path};
use dnf_pvf::{
    Archive,
    ani::{Animation, Value},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

#[derive(Deserialize)]
struct Manifest {
    packages: Vec<Pack>,
}

#[derive(Deserialize)]
struct Pack {
    output: PathBuf,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    sha256: String,
}

/// 每份资源目录仅保存首帧测量结果和清单索引，不保留 NPK 句柄或 IMG 正文。
#[derive(Default)]
pub(crate) struct BodyFrames(Mutex<Cache>);

#[derive(Default)]
struct Cache {
    images: BTreeMap<String, (PathBuf, String)>,
    frames: BTreeMap<(String, u32), Option<FrameBounds>>,
}

impl Cache {
    /// 只跟随项目重封清单中的相对路径，重复引用必须指向相同的原始 IMG。
    fn mount(&mut self, root: &Path, manifests: &[&str]) -> Result<()> {
        let mut images = BTreeMap::new();
        for name in manifests {
            let file = root.join(name);
            let manifest: Manifest = serde_json::from_slice(
                &std::fs::read(&file).with_context(|| file.display().to_string())?,
            )?;
            for pack in manifest.packages {
                ensure!(
                    pack.output
                        .components()
                        .all(|c| matches!(c, Component::Normal(_))),
                    "invalid body image package path"
                );
                let file = root.join(pack.output).canonicalize()?;
                ensure!(
                    file.starts_with(root),
                    "body image package escapes resource root"
                );
                for entry in pack.entries {
                    if let Some((_, previous)) = images.insert(
                        normalize_path(&entry.path),
                        (file.clone(), entry.sha256.clone()),
                    ) {
                        ensure!(
                            previous == entry.sha256,
                            "conflicting body image {}",
                            entry.path
                        );
                    }
                }
            }
        }
        self.images = images;
        Ok(())
    }

    /// ADBCE9、AD61F0 对无图、空路径和空像素帧返回零。IMG 链接先由原格式解析器解析。
    fn measure(&self, source: &Animation, motion_scale: f32) -> Result<Option<FrameBounds>> {
        let Some(frame) = source.frames.first() else {
            return Ok(None);
        };
        if frame.image_path_index < 0 {
            return Ok(Some(FrameBounds::default()));
        }
        let path = source
            .image_paths
            .get(frame.image_path_index as usize)
            .and_then(|p| p.text.as_deref())
            .context("invalid body image path")?;
        if path.is_empty() {
            return Ok(Some(FrameBounds::default()));
        }
        let key = format!("sprite/{}", normalize_path(path));
        let (file, sha) = self
            .images
            .get(&key)
            .with_context(|| format!("missing body image {key}"))?;
        let bytes = Package::open(file)?.read(&key)?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == *sha,
            "body image SHA256 mismatch {key}"
        );
        let image = Image::parse(&bytes)?;
        let index = usize::try_from(frame.image_frame.context("missing body frame")?)?;
        let (_, sprite) = image.resolve(index)?;
        if sprite.empty {
            return Ok(Some(FrameBounds::default()));
        }
        let mut scale = [1.; 2];
        let mut flip = 0;
        for p in &frame.parameters {
            match (p.code, &p.value) {
                (7, Value::FloatBits(bits)) => {
                    scale = [f32::from_bits(bits[0]), f32::from_bits(bits[1])]
                }
                (24, Value::Short(value)) => flip = *value,
                _ => {}
            }
        }
        Ok(Some(FrameBounds::new(
            frame.image_position,
            [sprite.trim_x.into(), sprite.trim_y.into()],
            [sprite.width.into(), sprite.height.into()],
            scale.map(|v| v * motion_scale),
            flip,
        )))
    }
}

impl BodyFrames {
    /// 同一目录、同一组清单共用缓存。只在实际装入主体时读取文件，服务端仅载入 MAP 时无需图像。
    pub(crate) fn first(
        &self,
        pvf: &Archive,
        manifests: &[&str],
        ani: &str,
        motion_scale: f32,
    ) -> Result<Option<FrameBounds>> {
        let mut cache = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("body frame cache poisoned"))?;
        // ADDB95..ADDBDB 先乘实例倍率，AD61F0 再取整。共用一份 ANI 的不同体型不能共用测量结果。
        let key = (ani.to_owned(), motion_scale.to_bits());
        if let Some(bounds) = cache.frames.get(&key) {
            return Ok(*bounds);
        }
        if cache.images.is_empty() {
            let root = pvf
                .source_directory()
                .context("body frame requires a PVF resource directory")?
                .canonicalize()?;
            cache.mount(&root, manifests)?;
        }
        let source = Animation::parse(&pvf.read(ani)?)?;
        let bounds = cache
            .measure(&source, motion_scale)
            .with_context(|| format!("body frame {ani}"))?;
        cache.frames.insert(key, bounds);
        Ok(bounds)
    }
}
