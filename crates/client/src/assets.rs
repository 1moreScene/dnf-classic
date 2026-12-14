//! 只读取已声明、已校验的 UI 素材，不依赖来源客户端目录。
use anyhow::{Context, Result, ensure};
use dnf_npk::{Archive, img::Image};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[derive(Clone)]
pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub canvas: [i32; 2],
    pub trim: [i32; 2],
    pub pixels: Arc<Vec<[u8; 4]>>,
    pub(crate) additive: Arc<OnceLock<Vec<[u8; 3]>>>,
}
impl Sprite {
    /// 未调色的 LINEARDODGE 重复使用同一张 IMG 时，仅首次合成计算源颜色乘 Alpha。
    pub(crate) fn additive_pixels(&self) -> &[[u8; 3]] {
        self.additive.get_or_init(|| {
            self.pixels
                .iter()
                .map(|p| [0, 1, 2].map(|i| ((u32::from(p[i]) * u32::from(p[3]) + 127) / 255) as u8))
                .collect()
        })
    }
}

pub struct Assets {
    pub(crate) root: PathBuf,
    font_profile: Value,
    dialog_fonts: Option<crate::font::DialogFonts>,
    images: BTreeMap<String, Vec<u8>>,
    sprites: BTreeMap<(String, usize), Sprite>,
    animations: BTreeMap<String, Arc<crate::animation::Clip>>,
    game_animations: BTreeMap<String, Arc<dnf_game::animation::AnimationClip>>,
    armor_resources: Option<Arc<dnf_game::character::action_effects::ArmorResources>>,
    equipment_index: Option<BTreeMap<u32, String>>,
    localized_tables: std::cell::RefCell<BTreeMap<u32, BTreeMap<String, String>>>,
    mounted_manifests: BTreeMap<String, [u8; 32]>,
    pub pvf: dnf_pvf::Archive,
    pub strings: crate::strings::CStringManager,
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
pub(crate) fn checked(root: &Path, record: &Value, field: &str) -> Result<Vec<u8>> {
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
    /// 个人信息与组队请求按同一个成长和觉醒索引读取职业名称。
    pub fn job_title(&self, character: &dnf_protocol::Character) -> Result<String> {
        let (_, declaration) = dnf_pvf::character::Document::for_job(&self.pvf, character.job)?;
        // 4E4EA0 → 4E4BE0：职业名称分开读取转职和觉醒，数值成长仍只用转职。
        let growth = character.grow_type();
        let title = match character.awakening_type() {
            0 => declaration.growtype_names.get(usize::from(growth)),
            1 => declaration
                .growtypes
                .get(&(growth + 1))
                .and_then(|group| group.awakening_names.as_ref())
                .map(|names| &names[0]),
            _ => None,
        }
        .context("job name outside native table")?;
        self.script_text(title)
    }

    /// 按原 string.lst 的表编号与 Citris StringPack 同名词条包解析脚本文本引用，不把键当作显示名。
    pub fn script_text(&self, value: &dnf_pvf::character::TextValue) -> Result<String> {
        use dnf_pvf::character::TextValue;
        match value {
            TextValue::Literal { text } => Ok(text.clone()),
            TextValue::Reference { table, key } => {
                // 同一档案内的技能名、说明、属性等引用共享原编号表，悬停不反复解码整个词条包。
                let mut cache = self.localized_tables.borrow_mut();
                if let std::collections::btree_map::Entry::Vacant(entry) = cache.entry(*table) {
                    let tables =
                        dnf_pvf::appearance::numbered_paths(&self.pvf.read("string.lst")?)?;
                    let path = tables.get(table).context("script string table missing")?;
                    let name = path
                        .rsplit('/')
                        .next()
                        .and_then(|file| file.strip_suffix(".kor.str"))
                        .context("unsupported localized string table")?;
                    entry.insert(self.chinese_strings(&format!("Strings/{name}.txt"))?);
                }
                cache[table]
                    .get(key)
                    .cloned()
                    .with_context(|| format!("localized string <{table}::{key}> missing"))
            }
        }
    }
    /// 通过当前 PVF 的编号清单解析装备路径，并缓存这一档案内的索引。
    pub fn equipment_path(&mut self, id: u32) -> Result<String> {
        if self.equipment_index.is_none() {
            self.equipment_index = Some(dnf_pvf::appearance::numbered_paths(
                &self.pvf.read("equipment/equipment.lst")?,
            )?);
        }
        Ok(format!(
            "equipment/{}",
            self.equipment_index
                .as_ref()
                .expect("equipment index")
                .get(&id)
                .with_context(|| format!("equipment {id} missing"))?
        ))
    }
    /// 为公共播放实例注册已解析的原始 ANI 及其 IMG 变化索引，不生成伪造 PVF 文件。
    pub fn varied_animation(
        &mut self,
        path: &str,
        variation: [u32; 2],
        timing_path: &str,
    ) -> Result<String> {
        let key = format!(
            "instance/{}/{}/{}/{}",
            normalize(path),
            variation[0],
            variation[1],
            normalize(timing_path)
        );
        if !self.animations.contains_key(&key) {
            let mut clip = (*self.animation(path)?).clone();
            let timing = self.animation(timing_path)?;
            let mut game_clip = (*self.game_animation(path)?).clone();
            for (frame, reference) in game_clip.frames.iter_mut().zip(&timing.frames) {
                frame.delay_ms = i32::try_from(reference.delay)?;
            }
            // 4DBD90 逐帧把主体延迟写入附加层，只覆盖双方均存在的帧。
            for (frame, reference) in clip.frames.iter_mut().zip(&timing.frames) {
                frame.delay = reference.delay;
            }
            for frame in &mut clip.frames {
                if let Some((image, _)) = &mut frame.image {
                    *image = crate::appearance::image_path(image, variation)?;
                }
            }
            self.animations.insert(key.clone(), Arc::new(clip));
            self.game_animations
                .insert(key.clone(), Arc::new(game_clip));
        }
        Ok(key)
    }
    /// 为游戏对象读取保留原循环、标志与攻击框的共享 ANI，不让 UI 时间轴决定角色动作。
    pub fn game_animation(
        &mut self,
        path: &str,
    ) -> Result<Arc<dnf_game::animation::AnimationClip>> {
        let key = normalize(path);
        if let Some(clip) = self.game_animations.get(&key) {
            return Ok(clip.clone());
        }
        let source = dnf_pvf::ani::Animation::parse(&self.pvf.read(&key)?)?;
        let clip = Arc::new(dnf_game::animation::AnimationClip::from_animation(&source)?);
        self.game_animations.insert(key, clip.clone());
        Ok(clip)
    }
    /// 同一资源根的全部活动角色共享霸体受击声明，独立播放时钟留在各角色上。
    pub(crate) fn armor_resources(
        &mut self,
    ) -> Result<Arc<dnf_game::character::action_effects::ArmorResources>> {
        use dnf_game::character::action_effects::{ARMOR_DAMAGE, ArmorResources};
        if let Some(resources) = &self.armor_resources {
            return Ok(resources.clone());
        }
        let light = self.game_animation(ARMOR_DAMAGE)?;
        let resources = Arc::new(ArmorResources::load(&self.pvf, light)?);
        self.armor_resources = Some(resources.clone());
        Ok(resources)
    }
    /// 相同清单复用已校验资源；只在完整挂载成功后登记摘要，仍拒绝跨清单同名覆盖或运行时清单变化。
    pub fn mount(&mut self, manifest_name: &str) -> Result<()> {
        let raw = fs::read(local_path(&self.root, manifest_name)?)?;
        let digest: [u8; 32] = Sha256::digest(&raw).into();
        if let Some(previous) = self.mounted_manifests.get(manifest_name) {
            ensure!(
                *previous == digest,
                "mounted resource manifest changed: {manifest_name}"
            );
            return Ok(());
        }
        let manifest: Value = serde_json::from_slice(&raw)?;
        ensure!(
            manifest["schema_version"] == 1,
            "unsupported resource manifest"
        );
        let mut additions = BTreeMap::new();
        for pack in manifest["packages"]
            .as_array()
            .context("packages missing")?
        {
            let raw = checked(&self.root, pack, "output")?;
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
                ensure!(
                    !self.images.contains_key(&name) && !additions.contains_key(&name),
                    "ambiguous mounted IMG {name}"
                );
                additions.insert(name, archive.read_entry(index)?);
            }
        }
        for file in manifest["files"].as_array().context("files missing")? {
            checked(&self.root, file, "path")?;
        }
        self.images.extend(additions);
        self.mounted_manifests.insert(manifest_name.into(), digest);
        Ok(())
    }

    /// 读取清单已校验的本地 GBK 词条包，不访问系统或原客户端目录。
    pub fn chinese_strings(&self, path: &str) -> Result<BTreeMap<String, String>> {
        let raw = fs::read(local_path(&self.root, path)?)?;
        let text = encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(&raw)
            .context("invalid GBK strings")?;
        Ok(text
            .lines()
            .filter(|line| !line.starts_with("//"))
            .filter_map(|line| line.split_once('>'))
            .map(|(key, value)| (key.into(), value.replace("\\n", "\n")))
            .collect())
    }

    /// 挂载本机 Citris 原始中文编号词条，角色窗口与公共弹窗按相同编号取文案。
    pub fn load_chinese_numbered_strings(&mut self) -> Result<()> {
        self.mount("character-language.json")?;
        let raw = fs::read(local_path(&self.root, "native/ui-numbered-zh.str")?)?;
        let text = encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(&raw)
            .context("invalid Chinese numbered strings")?;
        for line in text.lines() {
            if let Some((id, value)) = line.split_once('>')
                && !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_digit())
            {
                self.strings
                    .insert(id.parse()?, value.replace("\\n", "\n").replace("\\r", "\r"));
            }
        }
        Ok(())
    }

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
        let manifest_raw = fs::read(root.join("ui-resources.json"))?;
        let manifest: Value = serde_json::from_slice(&manifest_raw)?;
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
        let font_profile: Value = serde_json::from_slice(
            &fs::read(root.join("ui-font.json"))
                .context("configure UI font with tools/configure_ui_font.py")?,
        )?;
        ensure!(
            font_profile["schema_version"] == 1,
            "unsupported UI font configuration"
        );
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
            font_profile,
            dialog_fonts: None,
            images,
            sprites: BTreeMap::new(),
            animations: BTreeMap::new(),
            game_animations: BTreeMap::new(),
            armor_resources: None,
            equipment_index: None,
            localized_tables: Default::default(),
            mounted_manifests: [(
                "ui-resources.json".into(),
                Sha256::digest(&manifest_raw).into(),
            )]
            .into(),
            pvf,
            strings: strings.into(),
        })
    }

    /// 读取已明确登记和打包的字体，运行时不查询系统字体或按文件名隐式替换。
    pub fn font(&self) -> Result<crate::font::FontSource> {
        let faces = self.font_profile["faces"]
            .as_array()
            .context("UI font faces missing")?;
        let mut sources = Vec::new();
        for face in faces {
            sources.push(crate::font::FontFaceSource {
                raw: checked(&self.root, face, "path")?,
                index: usize::try_from(
                    face["face_index"]
                        .as_u64()
                        .context("UI font face index missing")?,
                )?,
                pixel_size: face["pixel_size"]
                    .as_f64()
                    .context("UI font pixel size missing")? as f32,
                preferred_ranges: face
                    .get("preferred_ranges")
                    .map(|ranges| serde_json::from_value(ranges.clone()))
                    .transpose()
                    .context("invalid UI font character ranges")?
                    .unwrap_or_default(),
            });
        }
        Ok(crate::font::FontSource {
            faces: sources,
            monochrome: self.font_profile["monochrome"]
                .as_bool()
                .context("UI font monochrome setting missing")?,
        })
    }

    /// 对话框首次打开时只读取一份指定 OTF，普通界面仍用原字体配置。
    pub(crate) fn dialog_fonts(&mut self) -> Result<&mut crate::font::DialogFonts> {
        if self.dialog_fonts.is_none() {
            let record: Value = serde_json::from_slice(
                &fs::read(self.root.join("npc-dialog-font.json"))
                    .context("configure NPC font with tools/configure_ui_font.py --npc-dialog")?,
            )?;
            let raw = checked(&self.root, &record, "path")?;
            let index = usize::try_from(
                record["face_index"]
                    .as_u64()
                    .context("dialog font face missing")?,
            )?;
            let metrics = serde_json::from_value(record)?;
            self.dialog_fonts = Some(crate::font::DialogFonts::new(raw, index, metrics)?);
        }
        self.dialog_fonts.as_mut().context("missing dialog fonts")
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
        let (_, frame) = image
            .resolve(index as usize)
            .with_context(|| format!("IMG {path} frame {index}"))?;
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
            additive: Default::default(),
        };
        self.sprites.insert(key, sprite.clone());
        Ok(sprite)
    }
}
