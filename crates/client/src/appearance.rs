//! 公共角色外观组合：从角色档案、服务端装备行、LAY 和 ANI 创建有序的独立播放实例。
use crate::{
    assets::{Assets, normalize},
    scene::Scene,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::Character;
use dnf_pvf::{
    appearance::{self, EquipmentAppearance, LayerDocument},
    ui::{Control, Parameters},
};

/// 只解释来源 ANI 使用的十进制变化占位符，按顺序代入 variation 的两个参数。
pub fn image_path(path: &str, variation: [u32; 2]) -> Result<String> {
    let mut rest = path;
    let mut result = String::new();
    let mut at = 0;
    while let Some(index) = rest.find('%') {
        result.push_str(&rest[..index]);
        rest = &rest[index..];
        ensure!(at < 2, "too many IMG path parameters");
        let (length, width) = if rest.starts_with("%04d") {
            (4, 4)
        } else if rest.starts_with("%02d") {
            (4, 2)
        } else if rest.starts_with("%d") {
            (2, 0)
        } else {
            anyhow::bail!("unsupported IMG path format")
        };
        result.push_str(&format!("{:0width$}", variation[at]));
        at += 1;
        rest = &rest[length..];
    }
    result.push_str(rest);
    Ok(result)
}

/// 选角预览复用公共休息动作组合，保持既有页面接口和动画实例名称。
pub fn add_preview(
    scene: &mut Scene,
    assets: &mut Assets,
    character: &Character,
    position: [i32; 2],
    _index: usize,
) -> Result<()> {
    add_rest(scene, assets, character, position).map(|_| ())
}

/// 按当前角色装备组合休息动作；4B305E 的城镇静止分支和选角都使用同一 Rest。
pub fn add_rest(
    scene: &mut Scene,
    assets: &mut Assets,
    character: &Character,
    position: [i32; 2],
) -> Result<i32> {
    AppearanceMotion::load(assets, character, "[rest motion]")?
        .add(scene, assets, character, position, false, false)
}

/// 已解析的有序装备动作；位置、朝向与播放实例由每个角色对象分别持有。
#[derive(Clone, Debug)]
pub struct AppearanceMotion {
    pub caption_height: i32,
    pub layers: Vec<String>,
    pub(crate) body_layer: usize,
    // 保留不含皮肤变化参数的主体动作路径，换装时仍能找到同一个动作。
    timing_path: String,
}
impl AppearanceMotion {
    /// 主体碰撞由 CHR 动画持有，只给装备层安装附加碰撞。
    pub fn additional_layers(&self) -> impl Iterator<Item = &String> {
        self.layers
            .iter()
            .enumerate()
            .filter_map(|(i, path)| (i != self.body_layer).then_some(path))
    }
    /// 原 4B13E0→AD89C0 的窗口预览固定绘制 Waiting 第零帧，使用职业原偏移与公共裁剪。
    pub fn add_preview_rect(
        scene: &mut Scene,
        assets: &mut Assets,
        character: &Character,
        name: &str,
        rect: [i32; 4],
    ) -> Result<()> {
        // 原 4B4212..4B429D 的职业顺序；位置属于预览消费者，不是城镇或动作的通用身高。
        const OFFSETS: [[i32; 2]; 6] =
            [[-10, 92], [2, 91], [-3, 120], [0, 76], [-11, 102], [0, 109]];
        let offset = OFFSETS
            .get(usize::from(character.job))
            .context("preview job outside native offset table")?;
        let position = [
            rect[0] + rect[2] / 2 + offset[0],
            rect[1] + rect[3] / 2 + offset[1],
        ];
        let motion = Self::load(assets, character, "[waiting motion]")?;
        let first = scene.document().controls.len();
        motion.add_named(
            scene,
            assets,
            &format!("{name}:{}", character.slot),
            position,
            false,
            false,
        )?;
        for index in first..scene.document().controls.len() {
            let id = crate::scene::ControlId(index);
            // 4B1460..4B1465 的末参数零是显式帧号，不能交给默认 ANI 时间轴自动播放。
            scene.seek_animation(id, 0)?;
            scene.play_animation(id, false, false)?;
            scene.set_clip(
                id,
                Some([
                    rect[0] - position[0],
                    rect[1] - position[1],
                    rect[2],
                    rect[3],
                ]),
            )?;
        }
        Ok(())
    }
    /// 从共同 CHR/LAY 声明解析指定动作，姓名高度仍按 Rest 主体首帧计算。
    pub fn load(assets: &mut Assets, character: &Character, motion_tag: &str) -> Result<Self> {
        Self::load_at(assets, character, motion_tag, None)
    }
    /// 普攻等列表动作同时选择主体和每个装备层的同一段号；各职业段数读取原声明。
    pub fn load_at(
        assets: &mut Assets,
        character: &Character,
        motion_tag: &str,
        index: Option<usize>,
    ) -> Result<Self> {
        let jobs = appearance::numbered_paths(&assets.pvf.read("character/character.lst")?)?;
        let chr = format!(
            "character/{}",
            jobs.get(&u32::from(character.job))
                .context("character job missing")?
        );
        // 907CCA 将 [rest motion] 写入职业记录 +C10，4B3CA0 再装入预览对象 +1EC。
        let declaration = dnf_pvf::character::Document::parse(&assets.pvf.read(&chr)?)?;
        let motion = declaration
            .motion(motion_tag, index)?
            .context("CHR motion missing")?;
        // 参考服默认行的线槽号不总是 EQU 类型。先按 PVF 建立默认部位，再用实际穿戴覆盖。
        assets.mount("default-weapon-resources.json")?;
        let catalog = assets.equipment()?;
        let mut equipped = std::collections::BTreeMap::new();
        for row in dnf_protocol::default_appearance(character.job)?
            .iter()
            .chain(&character.appearance)
        {
            if row.item == u32::MAX || row.slot > 10 {
                continue;
            }
            let item = catalog.visual(row.item, row.look, character.job)?;
            if item.clear_avatar() {
                // 464FF0 → 4DABF0，普通部位保留前面按职业建立的默认层。
                // 4DAD7A、4DADA6 另有两个默认部位不在参考服务端六行名册中。
                if let Some(id) = match (character.job, item.slot) {
                    (4, 2) => Some(55820),
                    (5, 0) => Some(1600000),
                    _ => None,
                } {
                    equipped.insert(item.slot, catalog.visual(id, 0, character.job)?);
                }
                continue;
            }
            equipped.insert(item.slot, item);
        }
        let skin_variation = equipped
            .get(&8)
            .and_then(|v| v.avatar.as_ref())
            .and_then(|a| a.variation)
            .context("missing skin variation")?;
        // 4B43B0 对部位和层号取交集，只删除目标部位登记过的层。
        let mut hidden = std::collections::BTreeSet::new();
        for avatar in equipped.values().filter_map(|v| v.avatar.as_ref()) {
            for slot in &avatar.hide_equipment {
                for priority in &avatar.hide_layer {
                    hidden.insert((*slot, *priority));
                }
            }
        }
        // AD9230 在负层之后绘制主体，再遍历非负附加层；主体不添加层偏移。
        let timing_path =
            dnf_pvf::character::resolve_path(&chr, motion)?.context("CHR rest motion empty")?;
        // 4B41EE → AD61F0(frame 0, top, true)：姓名高度取主体首帧墨迹顶边，不写死职业身高。
        let rest_motion = declaration
            .motion("[rest motion]", None)?
            .context("CHR rest motion missing")?;
        let rest_path = dnf_pvf::character::resolve_path(&chr, rest_motion)?
            .context("CHR rest motion empty")?;
        let base_path = assets.varied_animation(&rest_path, skin_variation, &rest_path)?;
        let base = assets.animation(&base_path)?;
        let frame = &base.frames[0];
        ensure!(
            frame.scale == [1.0; 2] && frame.rotation == 0.0 && frame.flip == 0,
            "transformed rest caption bounds require investigation"
        );
        ensure!(frame.image.is_some(), "rest body first image missing");
        let height = frame.bounds(assets, 1.)?.top;
        let mut layers = vec![(0, timing_path.clone(), skin_variation)];
        // 4B12F0 以已占用部位的 0 或空槽的 -1 起算，只有严格更高优先级才覆盖。
        let mut replacements = std::collections::BTreeMap::new();
        for item in equipped.values() {
            if let Some(expand) = item.avatar.as_ref().and_then(|a| a.expand_ani.as_ref()) {
                let target = u8::try_from(expand.parameters[0])?;
                let base = if equipped.contains_key(&target) {
                    0
                } else {
                    -1
                };
                let priority = expand.parameters[1];
                if priority > replacements.get(&target).map_or(base, |(p, _)| *p) {
                    replacements.insert(target, (priority, expand));
                }
            }
        }
        let mut sources = Vec::new();
        for (slot, item) in equipped {
            if slot >= 10 || slot == 8 || replacements.contains_key(&slot) {
                continue;
            }
            let weapon;
            let (variation, declared) = if let Some(avatar) = &item.avatar {
                // 未声明常规层的装扮不生成虚构图像，展开动画另存。
                if avatar.layers.is_empty() {
                    continue;
                }
                (
                    avatar.variation.context("missing avatar variation")?,
                    &avatar.layers,
                )
            } else {
                weapon =
                    EquipmentAppearance::for_job(&assets.pvf.read(&item.path)?, character.job)?;
                (weapon.variation, &weapon.layers)
            };
            let folder = item
                .path
                .rsplit_once('/')
                .context("equipment directory missing")?
                .0;
            sources.push((
                slot,
                folder,
                variation,
                declared.clone(),
                item.avatar.is_some(),
            ));
        }
        if !replacements.is_empty() {
            assets.mount("avatar-effects.json")?;
        }
        for (slot, (_, expand)) in replacements {
            sources.push((
                slot,
                expand.path.trim_end_matches(['/', char::from(92)]),
                expand.variation,
                expand.layers.clone(),
                true,
            ));
        }
        for (slot, folder, variation, declared, is_avatar) in sources {
            for layer in declared {
                let declaration = LayerDocument::parse(&assets.pvf.read(&layer.include)?)?;
                let priority = if layer.priority == 0 {
                    declaration.layer
                } else {
                    layer.priority
                };
                if hidden.contains(&(slot, priority)) {
                    continue;
                }
                let motion = declaration.motion_at(motion_tag, &layer.folder, index)?;
                let path = normalize(&format!("{folder}/{motion}"));
                if is_avatar && assets.missing_avatar_layer(&path, variation)? {
                    continue;
                }
                layers.push((priority, path, variation));
            }
        }
        layers.sort_by_key(|layer| layer.0);
        // 主体最先插入，稳定排序后位于所有负层之后、所有同优先级的装备之前。
        let body_layer = layers.partition_point(|layer| layer.0 < 0);
        let mut paths = Vec::new();
        for (_, path, variation) in layers {
            let path = assets.varied_animation(&normalize(&path), variation, &timing_path)?;
            paths.push(path);
        }
        Ok(Self {
            caption_height: height,
            body_layer,
            layers: paths,
            timing_path,
        })
    }
    /// 以原负层、主体、非负层顺序建立独立实例；角色播放由游戏公共时间轴驱动。
    pub fn add(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        character: &Character,
        position: [i32; 2],
        game_clock: bool,
        mirrored: bool,
    ) -> Result<i32> {
        self.add_named(
            scene,
            assets,
            &format!("appearance-{}-{}", character.slot, character.name),
            position,
            game_clock,
            mirrored,
        )
    }
    /// 同一组装备动作可由城镇和窗口分别拥有名称、时间轴和位置，不共享可变播放实例。
    pub(crate) fn add_named(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        name: &str,
        position: [i32; 2],
        game_clock: bool,
        mirrored: bool,
    ) -> Result<i32> {
        let first = scene.document().controls.len();
        for (number, path) in self.layers.iter().enumerate() {
            let id = scene.add_control(
                Control::new(
                    format!("{name}-{number}"),
                    position,
                    Parameters::Animation { path: path.clone() },
                )?,
                assets,
            )?;
            if game_clock {
                scene.use_game_animation(id, assets, mirrored)?;
            }
        }
        if game_clock {
            scene.register_appearance(
                name,
                &self.timing_path,
                first + self.body_layer,
                first..first + self.layers.len(),
            );
        }
        Ok(self.caption_height)
    }
}
