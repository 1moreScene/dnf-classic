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
    body_layer: usize,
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
        let skin = character
            .appearance
            .iter()
            .find(|a| a.slot == 8)
            .context("character skin missing")?;
        let skin_path =
            assets.equipment_path(if skin.look != 0 { skin.look } else { skin.item })?;
        let skin_config =
            EquipmentAppearance::for_job(&assets.pvf.read(&skin_path)?, character.job)?;
        // AD9230 在负层之后绘制主体，再遍历非负附加层；主体不添加层偏移。
        let timing_path =
            dnf_pvf::character::resolve_path(&chr, motion)?.context("CHR rest motion empty")?;
        // 4B41EE → AD61F0(frame 0, top, true)：姓名高度取主体首帧墨迹顶边，不写死职业身高。
        let rest_motion = declaration
            .motion("[rest motion]", None)?
            .context("CHR rest motion missing")?;
        let rest_path = dnf_pvf::character::resolve_path(&chr, rest_motion)?
            .context("CHR rest motion empty")?;
        let base_path = assets.varied_animation(&rest_path, skin_config.variation, &rest_path)?;
        let base = assets.animation(&base_path)?;
        let frame = &base.frames[0];
        ensure!(
            frame.scale == [1.0; 2] && frame.rotation == 0.0 && frame.flip == 0,
            "transformed rest caption bounds require investigation"
        );
        let (image, number) = frame
            .image
            .as_ref()
            .context("rest body first image missing")?;
        let sprite = assets.sprite(image, *number)?;
        let height = -(frame.position[1] + sprite.trim[1]);
        let mut layers = vec![(0, timing_path.clone(), skin_config.variation)];
        for item in &character.appearance {
            if item.slot == 8 {
                continue;
            }
            let path = assets.equipment_path(if item.look != 0 { item.look } else { item.item })?;
            let config = EquipmentAppearance::for_job(&assets.pvf.read(&path)?, character.job)?;
            let folder = path
                .rsplit_once('/')
                .context("equipment directory missing")?
                .0;
            for layer in config.layers {
                let declaration = LayerDocument::parse(&assets.pvf.read(&layer.include)?)?;
                let motion = declaration.motion_at(motion_tag, &layer.folder, index)?;
                layers.push((
                    if layer.priority == 0 {
                        declaration.layer
                    } else {
                        layer.priority
                    },
                    format!("{folder}/{motion}"),
                    config.variation,
                ));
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
    fn add_named(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        name: &str,
        position: [i32; 2],
        game_clock: bool,
        mirrored: bool,
    ) -> Result<i32> {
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
        Ok(self.caption_height)
    }
}
