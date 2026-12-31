//! 供逻辑端读取主体和装备帧的几何信息。使用客户端已重封的 IMG，不解压像素。
use crate::global::animation::GetAnimationFrameIndex;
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
struct Manifest<E = Vec<Entry>> {
    packages: Vec<Pack<E>>,
}

#[derive(Deserialize)]
struct Pack<E> {
    output: PathBuf,
    entries: E,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    sha256: String,
}

/// 每份资源目录仅保存测量结果和清单索引，不保留 NPK 句柄或 IMG 正文。
#[derive(Default)]
pub(crate) struct BodyFrames(Mutex<Cache>);

#[derive(Default)]
struct Cache {
    images: BTreeMap<String, (PathBuf, String)>,
    frames: BTreeMap<(String, u32), Option<FrameBounds>>,
    sprites: BTreeMap<String, Box<[Sprite]>>,
    last: BTreeMap<(String, u32), Option<[i32; 2]>>,
}

/// ADABE0 对位置向零截断。AD7B20 覆盖所有帧的比例，插值目标也使用覆盖值。
pub fn interpolate_image(
    position: &mut [i32; 2],
    scale: &mut [f32; 2],
    next_position: [i32; 2],
    next_scale: [f32; 2],
    offset: [i32; 2],
    rate: Option<[f32; 2]>,
    t: f32,
) {
    for i in 0..2 {
        let a = f64::from(position[i]);
        let b = f64::from(next_position[i].wrapping_add(offset[i]));
        position[i] = (a + (b - a) * f64::from(t)) as i32;
        if rate.is_none() {
            scale[i] += (next_scale[i] - scale[i]) * t;
        }
    }
}

/// 只缓存 IMG 链接解析后的裁剪信息，缩放和翻转仍由使用它的动画实例决定。
#[derive(Clone, Copy)]
struct Sprite {
    trim: [i16; 2],
    size: [u16; 2],
    empty: bool,
}

impl Sprite {
    /// 空图不使用 ANI 偏移。非空图交给和客户端绘制相同的边界计算。
    fn bounds(self, position: [i32; 2], scale: [f32; 2], flip: i16) -> FrameBounds {
        if self.empty {
            return FrameBounds::default();
        }
        crate::global::animation::GetAniRealImageSize(
            position,
            self.trim.map(i32::from),
            self.size.map(i32::from),
            scale,
            flip,
        )
    }
}

/// 主体动作只保留测量当前帧所需的字段，不复制 ANI 的音效和碰撞框。
#[derive(Default)]
pub(crate) struct BodyMotion {
    paths: Box<[Option<String>]>,
    frames: Box<[BodyFrame]>,
}

struct BodyFrame {
    path: i16,
    image: Option<i32>,
    position: [i32; 2],
    scale: [f32; 2],
    flip: i16,
    interpolate: bool,
    delay: u64,
}

impl BodyFrame {
    /// 读取 ANI 的图像编号、位移、缩放、插值、延时和翻转参数。
    fn read(frame: &dnf_pvf::ani::Frame) -> Self {
        let mut result = Self {
            path: frame.image_path_index,
            image: frame.image_frame,
            position: frame.image_position,
            scale: [1.; 2],
            flip: 0,
            interpolate: false,
            delay: 0,
        };
        for p in &frame.parameters {
            match (p.code, &p.value) {
                (7, Value::FloatBits(bits)) => {
                    result.scale = [f32::from_bits(bits[0]), f32::from_bits(bits[1])]
                }
                (10, Value::Byte(v)) => result.interpolate = *v != 0,
                (12, Value::Int(ms)) => result.delay = (*ms).max(0) as u64,
                (24, Value::Short(value)) => result.flip = *value,
                _ => {}
            }
        }
        result
    }
}

impl BodyMotion {
    /// 与碰撞时间轴共用 PVF 解析结果，不提前装入整张地图的所有 IMG。
    pub(crate) fn read(source: &Animation) -> Self {
        Self {
            paths: source
                .image_paths
                .iter()
                .map(|path| {
                    path.text
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map(|s| format!("sprite/{}", normalize_path(s)))
                })
                .collect(),
            frames: source.frames.iter().map(BodyFrame::read).collect(),
        }
    }

    /// 63D995 取当前主体缓存而非待机首帧。未进入首帧时和绘制器一样从第零帧取图。
    pub(crate) fn current(
        &self,
        bodies: &BodyFrames,
        clock: &super::CNRDAnimation,
        motion_scale: f32,
    ) -> Result<Option<FrameBounds>> {
        let index = GetAnimationFrameIndex(clock).unwrap_or(0);
        let Some(frame) = self.frames.get(index) else {
            return Ok(None);
        };
        let Some(key) = self
            .paths
            .get(frame.path as usize)
            .and_then(Option::as_deref)
        else {
            return Ok(Some(FrameBounds::default()));
        };
        let sprite = bodies
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("body frame cache poisoned"))?
            .sprite(
                key,
                usize::try_from(frame.image.context("missing body frame")?)?,
            )?;
        let offset = clock.image_position_offset;
        let mut position = std::array::from_fn(|i| frame.position[i].wrapping_add(offset[i]));
        let mut scale = frame.scale;
        if frame.interpolate
            && frame.delay > 0
            && let Some(next) = self
                .frames
                .get(index + 1)
                .or_else(|| clock.clip.looping.then(|| &self.frames[0]))
        {
            let t = (clock.visual_elapsed_ms(frame.delay) as f64 / frame.delay as f64).clamp(0., 1.)
                as f32;
            interpolate_image(
                &mut position,
                &mut scale,
                next.position,
                next.scale,
                offset,
                clock.image_rate,
                t,
            );
        }
        let scale = clock
            .image_rate
            .unwrap_or_else(|| scale.map(|s| s * motion_scale));
        Ok(Some(sprite.bounds(
            position,
            scale,
            clock.current_flip_type().unwrap_or(frame.flip),
        )))
    }
}

impl Cache {
    /// 只跟随项目重封清单中的相对路径，重复引用必须指向相同的原始 IMG。
    fn mount(&mut self, root: &Path, manifests: &[&str]) -> Result<()> {
        let mut images = BTreeMap::new();
        for name in manifests {
            let file = root.join(name);
            let data = std::fs::read(&file).with_context(|| file.display().to_string())?;
            // 普通装备用路径到摘要的映射，其余清单使用有序条目。两者沿用同一套路径和正文检查。
            let manifest: Manifest = if *name == "equipment-runtime.json" {
                let runtime: Manifest<BTreeMap<String, String>> = serde_json::from_slice(&data)?;
                Manifest {
                    packages: runtime.packages.into_iter().map(|pack| Pack {
                        output: pack.output,
                        entries: pack.entries.into_iter().map(|(path, sha256)| Entry {path, sha256}).collect(),
                    }).collect()
                }
            } else {
                serde_json::from_slice(&data)?
            };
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
    fn measure(&mut self, source: &Animation, motion_scale: f32, index: Option<usize>, variation: Option<[u32; 2]>) -> Result<Option<(FrameBounds,i32)>> {
        let last = index.is_none();
        let Some(frame) = (match index {Some(i) => source.frames.get(i), None => source.frames.last()}) else {
            return Ok(None);
        };
        if frame.image_path_index < 0 {
            return Ok((!last).then_some((FrameBounds::default(),0)));
        }
        let path = source
            .image_paths
            .get(frame.image_path_index as usize)
            .and_then(|p| p.text.as_deref())
            .context("invalid body image path")?;
        if path.is_empty() {
            return Ok((!last).then_some((FrameBounds::default(),0)));
        }
        let varied;
        let path = if let Some(parameters) = variation {
            varied = dnf_pvf::appearance::image_path(path, parameters)?;
            &varied
        } else {path};
        let key = format!("sprite/{}", normalize_path(path));
        // 6EFACD 倒地末帧没有纹理时跳过位移，首帧仍遵守原资源完整性检查。
        if last && !self.images.contains_key(&key) {return Ok(None);}
        let index = usize::try_from(frame.image_frame.context("missing body frame")?)?;
        let sprite = self.sprite(&key, index)?;
        let visual = BodyFrame::read(frame);
        Ok(Some((
            sprite.bounds(
                visual.position,
                visual.scale.map(|v| v * motion_scale),
                visual.flip,
            ),
            i32::from(sprite.size[0]),
        )))
    }

    /// 首次使用图集时校验正文并解析帧索引。追击跨帧或切换动作时不重复开包和校验。
    fn sprite(&mut self, key: &str, index: usize) -> Result<Sprite> {
        if !self.sprites.contains_key(key) {
            let (file, sha) = self
                .images
                .get(key)
                .with_context(|| format!("missing body image {key}"))?;
            let bytes = Package::open(file)?.read(key)?;
            ensure!(
                format!("{:x}", Sha256::digest(&bytes)) == *sha,
                "body image SHA256 mismatch {key}"
            );
            let image = Image::parse(&bytes)?;
            let sprites = (0..image.frames().len())
                .map(|i| {
                    let (_, sprite) = image.resolve(i)?;
                    Ok(Sprite {
                        trim: [sprite.trim_x, sprite.trim_y],
                        size: [sprite.width, sprite.height],
                        empty: sprite.empty,
                    })
                })
                .collect::<Result<Box<[_]>>>()?;
            self.sprites.insert(key.to_owned(), sprites);
        }
        self.sprites[key]
            .get(index)
            .copied()
            .with_context(|| format!("missing body frame {key} {index}"))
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
            .measure(&source, motion_scale, Some(0), None)
            .with_context(|| format!("body frame {ani}"))?.map(|(bounds,_)|bounds);
        cache.frames.insert(key, bounds);
        Ok(bounds)
    }

    /// 6EFAC8 读取倒地末帧纹理原宽和 AD61F0 的左边距。与首帧共用同一份清单索引。
    pub(crate) fn last_width_left(&self,pvf:&Archive,ani:&str,motion_scale:f32)->Result<Option<[i32;2]>> {
        let mut cache=self.0.lock().map_err(|_|anyhow::anyhow!("body frame cache poisoned"))?;
        let key=(ani.to_owned(),motion_scale.to_bits());
        if let Some(bounds)=cache.last.get(&key){return Ok(*bounds);}
        let source=Animation::parse_for_playback(&pvf.read(ani)?)?;
        let bounds=cache.measure(&source,motion_scale,None,None)
            .with_context(||format!("down frame {ani}"))?.map(|(frame,width)|[width,frame.left]);
        cache.last.insert(key,bounds);
        Ok(bounds)
    }

    /// 706E70…706FF7 用武器层的原图裁剪尺寸与偏移，忽略显示倍率和镜像展开。
    pub(crate) fn attack_image(&self, pvf: &Archive, manifests: &[&str], source: &Animation, index: usize) -> Result<Option<[i32; 4]>> {
        let Some(frame) = source.frames.get(index).filter(|f| f.image_path_index >= 0) else {return Ok(None)};
        let Some(path) = source.image_paths.get(frame.image_path_index as usize)
            .and_then(|p| p.text.as_deref()).filter(|s| !s.is_empty()) else {return Ok(None)};
        let mut cache = self.0.lock().map_err(|_| anyhow::anyhow!("body frame cache poisoned"))?;
        if cache.images.is_empty() {
            let root = pvf.source_directory().context("attack image directory")?.canonicalize()?;
            cache.mount(&root, manifests)?;
        }
        let key = format!("sprite/{}", normalize_path(path));
        let sprite = cache.sprite(&key, frame.image_frame.context("missing attack image")?.try_into()?)?;
        if sprite.size == [1,1] || sprite.empty {return Ok(None)}
        let [x,y] = frame.image_position;
        let [u,v] = sprite.trim.map(i32::from);
        let [w,h] = sprite.size.map(i32::from);
        Ok(Some([x + u, -(y + v + h), w, h]))
    }

    /// 748895→AD8030→AD61F0。仅当职业动作登记了装备帧时，才读这个变化编号的 IMG 元数据。
    pub(crate) fn weapon(
        &self, pvf: &Archive, source: &Animation, variation: [u32; 2], index: usize,
    ) -> Result<FrameBounds> {
        let mut cache = self.0.lock().map_err(|_| anyhow::anyhow!("body frame cache poisoned"))?;
        if cache.images.is_empty() {
            let root = pvf.source_directory().context("weapon frame requires a PVF resource directory")?.canonicalize()?;
            cache.mount(&root, &["equipment-runtime.json", "default-weapon-resources.json", "job-resources.json"])?;
        }
        Ok(cache.measure(source, 1., Some(index), Some(variation))?
            .map(|(bounds, _)| bounds).unwrap_or_default())
    }
}
