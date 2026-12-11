//! 只读取已声明、已校验的 UI 素材，不依赖来源客户端目录。
use anyhow::{Context, Result, ensure};
use dnf_npk::{Archive, img::Image};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub canvas: [i32; 2],
    pub trim: [i32; 2],
    pub pixels: Arc<Vec<[u8; 4]>>,
}

pub struct Assets {
    root: PathBuf,
    images: BTreeMap<String, Vec<u8>>,
    sprites: BTreeMap<(String, usize), Sprite>,
    animations: BTreeMap<String, Arc<crate::animation::Clip>>,
    pub pvf: dnf_pvf::Archive,
    pub strings: BTreeMap<i32, String>,
}

/// 只折叠素材虚拟路径的 ASCII 大小写和斜杠。
pub fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

/// 检查清单相对路径，防止绝对路径、盘符和父目录逃逸。
fn local_path(root: &Path, path: &str) -> Result<PathBuf> {
    ensure!(
        !path.contains(['\\', ':']) && !path.is_empty(),
        "invalid manifest path"
    );
    ensure!(
        Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_))),
        "manifest path escapes asset root"
    );
    Ok(root.join(path))
}

/// 读取清单中的完整文件并核对 SHA-256，正文变化时明确失败。
fn checked(root: &Path, record: &Value, field: &str) -> Result<Vec<u8>> {
    let name = record[field].as_str().context("manifest path missing")?;
    let raw = fs::read(local_path(root, name)?).with_context(|| name.to_owned())?;
    let expected = record["sha256"]
        .as_str()
        .context("manifest SHA256 missing")?;
    ensure!(
        format!("{:x}", Sha256::digest(&raw)) == expected,
        "asset SHA256 mismatch: {name}"
    );
    Ok(raw)
}

impl Assets {
    /// 从当前 PVF 加载动画并缓存不可变帧，各控件持有各自播放实例。
    pub fn animation(&mut self, path: &str) -> Result<Arc<crate::animation::Clip>> {
        let path = normalize(path);
        if !self.animations.contains_key(&path) {
            let clip = crate::animation::Clip::parse(&self.pvf.read(&path)?)?;
            self.animations.insert(path.clone(), Arc::new(clip));
        }
        Ok(self.animations[&path].clone())
    }
    /// 按明确清单挂载选取后的 NPK，拒绝任何跨包重复虚拟名称。
    pub fn open(root: &Path) -> Result<Self> {
        let manifest: Value = serde_json::from_slice(&fs::read(root.join("ui-resources.json"))?)?;
        ensure!(
            manifest["schema_version"] == 1,
            "unsupported UI resource manifest"
        );
        let mut images = BTreeMap::new();
        for pack in manifest["packages"]
            .as_array()
            .context("packages missing")?
        {
            let raw = checked(root, pack, "output")?;
            let mut archive = Archive::new(
                std::io::Cursor::new(raw),
                &dnf_npk::FILENAME_KEY,
                Default::default(),
            )?;
            let entries: Vec<_> = archive
                .entries()
                .iter()
                .map(|e| (e.index, normalize(&e.path)))
                .collect();
            for (index, name) in entries {
                ensure!(!images.contains_key(&name), "ambiguous mounted IMG {name}");
                images.insert(name, archive.read_entry(index)?);
            }
        }
        let pvf_raw = fs::read(root.join("Script.pvf"))?;
        // PVF 是可编辑归档；来源 SHA 仅记录 provenance，运行时以目录和条目 CRC 校验当前版本。
        let pvf = dnf_pvf::Archive::from_bytes(pvf_raw, &Default::default())?;
        for font in manifest["fonts"].as_array().context("fonts missing")? {
            checked(root, font, "path")?;
        }
        let raw = checked(root, &manifest["native_strings"], "path")?;
        let text = encoding_rs::EUC_KR
            .decode_without_bom_handling_and_without_replacement(&raw)
            .context("invalid CP949 numbered strings")?;
        let mut strings = BTreeMap::new();
        for line in text.lines() {
            if let Some((id, value)) = line.split_once('>')
                && !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_digit())
            {
                strings.insert(id.parse()?, value.replace("\\n", "\n").replace("\\r", "\r"));
            }
        }
        Ok(Self {
            root: root.to_owned(),
            images,
            sprites: BTreeMap::new(),
            animations: BTreeMap::new(),
            pvf,
            strings,
        })
    }

    /// 读取打包后的原始默认字体，不使用操作系统替代字体。
    pub fn font(&self) -> Result<Vec<u8>> {
        Ok(fs::read(self.root.join("Fonts/Dotum_Win7.ttf"))?)
    }

    /// 将 IMG 原始颜色转换为 RGBA 并缓存，保留裁剪位置和逻辑画布尺寸。
    pub fn sprite(&mut self, path: &str, index: i32) -> Result<Sprite> {
        ensure!(index >= 0, "negative IMG frame index");
        let path = normalize(path);
        let path = if path.starts_with("sprite/") {
            path
        } else {
            format!("sprite/{path}")
        };
        let key = (path.clone(), index as usize);
        if let Some(sprite) = self.sprites.get(&key) {
            return Ok(sprite.clone());
        }
        let raw = self
            .images
            .get(&path)
            .with_context(|| format!("IMG not packaged: {path}"))?;
        let image = Image::parse(raw)?;
        let (_, frame) = image.resolve(index as usize)?;
        let mut pixels = Vec::new();
        if let Some(raw) = image.decode_frame(index as usize)? {
            for chunk in raw.chunks_exact(if frame.color == 16 { 4 } else { 2 }) {
                let rgba = match frame.color {
                    14 => {
                        let p = u16::from_le_bytes(chunk.try_into()?);
                        let cv = |v: u16| ((v << 3) | (v >> 2)) as u8;
                        [
                            cv((p >> 10) & 31),
                            cv((p >> 5) & 31),
                            cv(p & 31),
                            if p & 0x8000 != 0 { 255 } else { 0 },
                        ]
                    }
                    15 => {
                        let p = u16::from_le_bytes(chunk.try_into()?);
                        [
                            ((p >> 8) & 15) as u8 * 17,
                            ((p >> 4) & 15) as u8 * 17,
                            (p & 15) as u8 * 17,
                            (p >> 12) as u8 * 17,
                        ]
                    }
                    16 => [chunk[2], chunk[1], chunk[0], chunk[3]],
                    _ => unreachable!(),
                };
                pixels.push(rgba);
            }
        }
        let sprite = Sprite {
            width: frame.width as usize,
            height: frame.height as usize,
            canvas: [frame.canvas_width as i32, frame.canvas_height as i32],
            trim: [frame.trim_x as i32, frame.trim_y as i32],
            pixels: Arc::new(pixels),
        };
        self.sprites.insert(key, sprite.clone());
        Ok(sprite)
    }
}
