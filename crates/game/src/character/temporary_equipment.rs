//! 4F7670 的 CNRDEquipment 缓存与 4C6F50/4DBE80 的临时装备双列表。
//! 临时装备不写穿戴槽或角色物品属性，主体和攻击层在相同的原层号下增删。
use super::motion_player::BodyMotion;
use crate::animation::AnimationClip;
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    Archive,
    appearance::{EquipmentAppearance, LayerDocument},
    equipment::Equipment,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

type Motion = (String, usize);

/// 原装备层记录分别持有主体与攻击动作；同一 ANI 的不变声明供两个消费者共享。
#[derive(Debug)]
pub struct EquipmentAnimationLayer {
    pub priority: i32,
    paths: BTreeMap<Motion, String>,
    clips: BTreeMap<Motion, Arc<AnimationClip>>,
}
impl EquipmentAnimationLayer {
    /// CHR 与 LAY 共用声明标签和表内段号，不能以技能编号查询额外动作。
    pub fn animation(&self, motion: BodyMotion) -> Option<(&str, &Arc<AnimationClip>)> {
        let (tag, index) = motion.declaration();
        self.animation_at(tag, index.unwrap_or(0))
    }
    /// MOB 与角色按各自动作表传同一 LAY 标签和段号；缓存不假定怪物使用角色状态枚举。
    pub fn animation_at(&self, tag: &str, index: usize) -> Option<(&str, &Arc<AnimationClip>)> {
        let key = (tag.to_ascii_lowercase(), index);
        self.paths
            .get(&key)
            .zip(self.clips.get(&key))
            .map(|(path, clip)| (path.as_str(), clip))
    }
}

/// 原虚表 D29DFC；此处只缓存已证实的动画记录，装备数值仍由正式穿戴所有者处理。
#[derive(Debug)]
pub struct CNRDEquipment {
    pub path: String,
    pub part: u8,
    pub variation: [u32; 2],
    pub layers: Vec<EquipmentAnimationLayer>,
}
impl CNRDEquipment {
    /// 4F7670 不要求物品注册号，466400 按所属职业建立动作；不为 custom EQU 伪造库存物品。
    pub fn load(pvf: &Archive, path: &str, job: u8) -> Result<Self> {
        let path = path.replace('\\', "/").to_ascii_lowercase();
        let raw = pvf.read(&path)?;
        let equipment = Equipment::unregistered(path.clone(), &raw)?;
        let mut sources = Vec::new();
        let variation;
        if let Some(avatar) = &equipment.avatar {
            variation = avatar.variation.unwrap_or([0; 2]);
            let declared = if avatar.animation_jobs.iter().next().is_none() {
                &avatar.layers
            } else {
                let job_name = dnf_pvf::equipment::JOBS
                    .get(usize::from(job))
                    .context("invalid equipment animation job")?;
                avatar
                    .animation_jobs
                    .get(*job_name)
                    .unwrap_or(&avatar.layers)
            };
            for layer in declared {
                sources.push((
                    layer.priority,
                    Some(layer.folder.as_str()),
                    LayerDocument::parse(&pvf.read(&layer.include)?)?,
                ));
            }
            for layer in &avatar.inline_layers {
                sources.push((layer.layer, None, layer.clone()));
            }
        } else {
            let appearance = EquipmentAppearance::for_job(&raw, job)?;
            variation = appearance.variation.unwrap_or([0; 2]);
            for layer in &appearance.layers {
                // 所有字符串必须存活到路径展开结束，普通装备在此分支独立完成。
                let lay = LayerDocument::parse(&pvf.read(&layer.include)?)?;
                sources.push((layer.priority, None, lay));
            }
            // 普通装备的 folder 来自同一份声明，不按武器名称推导。
            let mut layers = Vec::new();
            let mut cache = BTreeMap::new();
            for (layer, (_, _, lay)) in appearance.layers.iter().zip(sources) {
                layers.push(Self::read_layer(
                    pvf,
                    &path,
                    layer.priority,
                    Some(&layer.folder),
                    &lay,
                    &mut cache,
                )?);
            }
            return Ok(Self {
                path,
                part: equipment.slot,
                variation,
                layers,
            });
        }
        let mut cache = BTreeMap::new();
        let mut layers = Vec::new();
        for (priority, subfolder, lay) in sources {
            layers.push(Self::read_layer(
                pvf, &path, priority, subfolder, &lay, &mut cache,
            )?);
        }
        Ok(Self {
            path,
            part: equipment.slot,
            variation,
            layers,
        })
    }

    /// 466400 展开整张 LAY；同文件重复段可共享不变帧，安装时再按 4DBD90 复制主体延迟。
    fn read_layer(
        pvf: &Archive,
        source: &str,
        priority: i32,
        subfolder: Option<&str>,
        lay: &LayerDocument,
        cache: &mut BTreeMap<String, Arc<AnimationClip>>,
    ) -> Result<EquipmentAnimationLayer> {
        let mut paths = BTreeMap::new();
        let mut clips = BTreeMap::new();
        for (tag, declarations) in &lay.motions {
            for (index, declared) in declarations.iter().enumerate() {
                if declared.is_empty() {
                    continue;
                }
                let declared = if let Some(subfolder) = subfolder {
                    lay.motion_at(
                        tag,
                        subfolder,
                        matches!(tag.as_str(), "[attack motion]" | "[etc motion]").then_some(index),
                    )?
                } else {
                    declared.clone()
                };
                let path = dnf_pvf::passive_object::relative(source, &declared)?;
                if !cache.contains_key(&path) {
                    let ani = dnf_pvf::ani::Animation::parse(&pvf.read(&path)?)?;
                    cache.insert(path.clone(), Arc::new(AnimationClip::from_animation(&ani)?));
                }
                paths.insert((tag.clone(), index), path.clone());
                clips.insert((tag.clone(), index), cache[&path].clone());
            }
        }
        Ok(EquipmentAnimationLayer {
            priority: if priority == 0 { lay.layer } else { priority },
            paths,
            clips,
        })
    }
}

/// 该集合对应角色挂接的独立装备缓存，项目内部修订号仅供绘制缓存失效。
#[derive(Clone, Default, Debug)]
pub struct TemporaryEquipment {
    resources: BTreeMap<String, Arc<CNRDEquipment>>,
    active: Vec<String>,
    hidden: BTreeSet<i32>,
    revision: u64,
}
impl TemporaryEquipment {
    /// 首次创建原资源缓存，不自动装入穿戴槽或启用动画。
    pub fn cache(&mut self, pvf: &Archive, path: &str, job: u8) -> Result<String> {
        let key = path.replace('\\', "/").to_ascii_lowercase();
        if !self.resources.contains_key(&key) {
            self.resources
                .insert(key.clone(), Arc::new(CNRDEquipment::load(pvf, &key, job)?));
        }
        Ok(key)
    }
    /// 换装以 EQU 声明的部位替换构造时装备，不依赖当前动作是否有该层。
    pub(crate) fn part(&self,path:&str)->Option<usize>{
        self.resources.get(path).map(|e|usize::from(e.part))
    }
    /// 6F8F10 先撤销同一缓存再重挂，重复施放不会叠出第二份图像和攻击框。
    pub fn activate(&mut self, path: &str, enabled: bool) -> Result<()> {
        ensure!(
            self.resources.contains_key(path),
            "uncached temporary equipment {path}"
        );
        let previous = self.active.len();
        self.active.retain(|value| value != path);
        if enabled {
            self.active.push(path.to_owned());
        }
        if enabled || previous != self.active.len() {
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }
    /// 4C7E30 只收前十一穿戴位的原 [hide layer] ID，不用 [hide equipment] 交集代替。
    pub fn set_hidden_layers(&mut self, hidden: BTreeSet<i32>) {
        if self.hidden != hidden {
            self.hidden = hidden;
            self.revision = self.revision.wrapping_add(1);
        }
    }
    /// 修订号改变时失效当前对象的绘制组合，不改 ANI 共享声明或别的角色实例。
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// 新副本撤销挂接关系，已经装载的同版资源缓存仍由角色持有。
    pub fn clear(&mut self) {
        if !self.active.is_empty() {
            self.active.clear();
            self.revision = self.revision.wrapping_add(1);
        }
    }
    /// 主体绘制与攻击框共用此选择，空动作和被隐藏的层均不产生替代 ANI。
    pub fn layers(
        &self,
        motion: BodyMotion,
    ) -> impl Iterator<Item = (i32, u8, [u32; 2], &str, &Arc<AnimationClip>)> {
        let (tag, index) = motion.declaration();
        self.layers_at(tag, index.unwrap_or(0))
    }
    /// 与原两套动作记录相同的通用标签查询；怪物桥接传自己的原表标签，不经过角色技能号。
    pub fn layers_at<'a>(
        &'a self,
        tag: &'a str,
        index: usize,
    ) -> impl Iterator<Item = (i32, u8, [u32; 2], &'a str, &'a Arc<AnimationClip>)> + 'a {
        self.active.iter().flat_map(move |path| {
            let resource = &self.resources[path];
            resource
                .layers
                .iter()
                .filter(move |layer| !self.hidden.contains(&layer.priority))
                .filter_map(move |layer| {
                    layer.animation_at(tag, index).map(|(path, clip)| {
                        (
                            layer.priority,
                            resource.part,
                            resource.variation,
                            path,
                            clip,
                        )
                    })
                })
        })
    }
}

/// 强拳原 EQU 的整张 LAY 经公共缓存装入，重施、隐藏与撤销在双消费者前保持一致。
#[test]
#[cfg(test)]
fn noirpera_fighter_temporary_equipment_cache() -> Result<()> {
    use crate::character::action_entry::ActionMotion;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut cache = TemporaryEquipment::default();
    let path = cache.cache(
        &pvf,
        "equipment/character/fighter/custom/slowdownpowerup.equ",
        1,
    )?;
    let motion = BodyMotion {
        action: ActionMotion::Extra,
        index: 54,
    };
    assert_eq!(cache.layers(motion).count(), 0);
    cache.activate(&path, true)?;
    let layer = cache.layers(motion).next().unwrap();
    assert_eq!((layer.0, layer.1, layer.2), (2800, 3, [0; 2]));
    assert!(layer.3.ends_with("/skill_slowdownpowerup/dashpunch.ani"));
    assert!(!layer.4.frames.is_empty());
    cache.activate(&path, true)?;
    assert_eq!(cache.layers(motion).count(), 1);
    cache.set_hidden_layers(BTreeSet::from([2800]));
    assert_eq!(cache.layers(motion).count(), 0);
    cache.set_hidden_layers(BTreeSet::new());
    assert_eq!(cache.layers(motion).count(), 1);
    cache.activate(&path, false)?;
    assert_eq!(cache.layers(motion).count(), 0);
    Ok(())
}

/// CNAdor2 的原 MageFireGlow 内嵌 LAY 不需要角色职业枚举，可按怪物动作表的原标签访问。
#[cfg(test)]
#[test]
fn noirpera_equipment_monster_inline() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut cache = TemporaryEquipment::default();
    let path = cache.cache(&pvf, "equipment/monster/spirit/magefireglow.equ", 255)?;
    cache.activate(&path, true)?;
    let layer = cache
        .layers_at("[attack motion]", 1)
        .next()
        .context("missing inline monster attack layer")?;
    assert_eq!((layer.0, layer.1, layer.2), (1000, 2, [0; 2]));
    assert!(layer.3.ends_with("/magefireglow/attack2start.ani"));
    assert!(!layer.4.frames.is_empty());
    assert!(
        cache
            .layers_at("[etc motion]", 3)
            .next()
            .unwrap()
            .3
            .ends_with("/magefireglow/attack2loop.ani")
    );
    cache.activate(&path, false)?;
    assert_eq!(cache.layers_at("[attack motion]", 1).count(), 0);
    Ok(())
}
