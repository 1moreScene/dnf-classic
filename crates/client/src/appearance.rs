//! 公共角色外观组合：从角色档案、服务端装备行、LAY 和 ANI 创建有序的独立播放实例。
use crate::{
    assets::{Assets, normalize},
    scene::Scene,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::Character;
pub(crate) mod career;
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

/// 4B52D9、4B58CC 的两种昵称显示方式。
#[derive(Clone, Copy)]
pub(crate) enum PlayerLabel {
    Apc(i32),
    Level(i32),
    Rank(i32),
}

/// 4B4B70 接收角色投影后的头顶位置，等级和姓名间隔 3 像素，整组水平居中。
pub(crate) fn draw_player_name(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut crate::font::Font,
    prefix: &str,
    [x, head_y]: [i32; 2],
    name: &str,
    label: PlayerLabel,
    in_party: bool,
) -> Result<()> {
    use crate::layout;

    let (level, rank) = match label {
        PlayerLabel::Level(value) | PlayerLabel::Apc(value) => (format!("Lv.{value}"), None),
        PlayerLabel::Rank(grade) => (
            String::new(),
            Some(assets.sprite("interface/pvp_ranksmall.img", grade)?),
        ),
    };
    let level_width = if let Some(rank) = &rank {
        rank.width as i32 + rank.trim[0]
    } else {
        font.width(&level)?
    };
    let width = level_width + 3 + font.width(name)?;
    let start = [x - width / 2, head_y - 24];
    // 440150 仅在游戏模式 7 返回真；普通城镇和地下城走 4B5600，开启共享字形缓存描边。
    let style = dnf_pvf::ui::TextStyle {
        string_id: 0,
        width: u16::MAX,
        alignment: 0,
        bold: false,
        outline: true,
        line_limit: 1,
        // 4B5385 普通 APC 默认文字颜色，角色队伍标志与 APC 的同队判断独立。
        rgba: if matches!(label, PlayerLabel::Apc(_)) {
            [179, 179, 179, 255]
        } else if in_party {
            [255, 231, 0, 255]
        } else {
            [255; 4]
        },
    };
    if let PlayerLabel::Rank(grade) = label {
        // 4B5BF4 与 4B5D84 共用基准，段位比姓名上移三像素。
        let pos = [start[0], start[1] - 3];
        layout::additive_image(
            scene,
            assets,
            &format!("{prefix}-rank-glow"),
            "interface/pvp_ranksmallglow.img",
            grade,
            pos,
        )?;
        layout::image(
            scene,
            assets,
            &format!("{prefix}-rank"),
            "interface/pvp_ranksmall.img",
            grade,
            pos,
        )?;
    } else {
        layout::styled_text(
            scene,
            assets,
            font,
            &format!("{prefix}-level"),
            &level,
            start,
            style,
        )?;
    }
    layout::styled_text(
        scene,
        assets,
        font,
        &format!("{prefix}-name"),
        name,
        [start[0] + level_width + 3, start[1]],
        style,
    )?;
    Ok(())
}

/// 同一角色的武器和转职装备各自保留颜色、持续时间与去重键。
#[derive(Clone, Copy, Debug)]
pub(crate) struct SpectrumLayer {
    pub slot: u8,
    pub priority: i32,
    pub index: usize,
    pub color: [u8; 4],
    pub life: i32,
}

/// 已解析的有序装备动作；位置、朝向与播放实例由每个角色对象分别持有。
#[derive(Clone, Debug)]
pub struct AppearanceMotion {
    pub(crate) career: Option<(u8, u8)>,
    pub caption_height: i32,
    pub layers: Vec<String>,
    pub(crate) body_layer: usize,
    pub(crate) weapon_layers: Vec<usize>,
    pub(crate) weapon_priorities: Vec<i32>,
    pub(crate) spectra: Vec<SpectrumLayer>,
    title: Option<(String, [i32; 2])>,
    // 保留不含皮肤变化参数的主体动作路径，换装时仍能找到同一个动作。
    timing_path: String,
}
impl AppearanceMotion {
    /// 466400、45E540 和 4C6E60 按称号目录取第一项。首图不可用时不影响角色其他层。
    fn title_clip(
        assets: &mut Assets,
        item: &dnf_pvf::equipment::Equipment,
    ) -> Result<Option<(String, [i32; 2])>> {
        let Some(name) = item
            .parameters
            .as_ref()
            .and_then(|p| p.custom_animation.first())
            .filter(|n| !n.is_empty())
        else {
            return Ok(None);
        };
        let path = dnf_pvf::passive_object::relative(&item.path, name)?;
        assets.mount("equipment-title-resources.json")?;
        let Ok(clip) = assets.animation(&path) else {
            return Ok(None);
        };
        let Some((image, index)) = clip.frames.first().and_then(|f| f.image.as_ref()) else {
            return Ok(None);
        };
        let Ok(sprite) = assets.sprite(image, *index) else {
            return Ok(None);
        };
        assets.check_title_frames(&path)?;
        Ok(Some((
            path,
            [sprite.width.try_into()?, sprite.height.try_into()?],
        )))
    }
    /// 4B4D9C、4B52D6 用首图尺寸对齐称号，地下城按角色时间更新，城镇继承原播放实例。
    pub(crate) fn draw_title(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        name: &str,
        [x, y]: [i32; 2],
        height: i32,
        dungeon_time: Option<i32>,
    ) -> Result<()> {
        let Some((path, [width, h])) = &self.title else {
            return Ok(());
        };
        if dungeon_time.is_none() && assets.show_rank {
            return Ok(());
        }
        let top = if dungeon_time.is_some() {
            34 + 26
        } else {
            12 + h + 17
        };
        let id = scene.add_control(
            Control::new(
                format!("{name}-title"),
                [x - width / 2, y - height - top],
                Parameters::Animation { path: path.clone() },
            )?,
            assets,
        )?;
        if let Some(now) = dungeon_time {
            let mut clock =
                dnf_game::animation::CNRDAnimation::new(assets.game_animation(path)?, 0)?;
            clock.seek_elapsed(now, now)?;
            clock.advance(now)?;
            scene.sync_game_animation(id, &clock, false, 1.)?;
        } else {
            scene.use_game_animation(id, assets, false)?;
        }
        Ok(())
    }
    /// 主体碰撞由 CHR 动画持有，只给装备层安装附加碰撞。
    pub fn additional_layers(&self) -> impl Iterator<Item = &String> {
        self.layers
            .iter()
            .enumerate()
            .filter_map(|(i, path)| (i != self.body_layer).then_some(path))
    }
    /// 装扮栏和个人信息按各自脚点绘制同一套 Rest 外观，各窗口独立持有播放实例。
    pub(crate) fn add_rest_preview(
        scene: &mut Scene,
        assets: &mut Assets,
        character: &Character,
        name: &str,
        position: [i32; 2],
    ) -> Result<()> {
        let rest = Self::load(assets, character, "[rest motion]")?;
        rest.add_named(
            scene,
            assets,
            &format!("{name}:{}", character.slot),
            position,
            true,
            false,
        )?;
        Ok(())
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
        let motion = Self::load(assets, character, "[waiting motion]")?;
        motion.draw_preview_rect(scene, assets, character.slot, name, rect, *offset)
    }

    /// 角色预览和 4CE250 使用各自的职业偏移，复用首帧绘制和矩形裁剪。
    pub(crate) fn draw_preview_rect(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        slot: u16,
        name: &str,
        rect: [i32; 4],
        offset: [i32; 2],
    ) -> Result<()> {
        let position = [
            rect[0] + rect[2] / 2 + offset[0],
            rect[1] + rect[3] / 2 + offset[1],
        ];
        let first = scene.document().controls.len();
        self.add_named(
            scene,
            assets,
            &format!("{name}:{slot}"),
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
        let mut career = (character.grow_type() != 0).then_some((character.job, character.grow_type()));
        for avatar in equipped.values().filter_map(|v| v.avatar.as_ref()) {
            // 4B35D0、4B9FA1 将显隐判断应用到转职外观，职业名称和已学技能仍保留。
            if avatar.hide_growtype_avatar.contains(&i32::from(character.grow_type())) {
                career = None;
            }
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
        let mut layers = vec![(0, timing_path.clone(), skin_variation, 8)];
        let mut career_spectrum = None;
        if let Some((job, grow)) = career {
            assets.mount_career()?;
            if let Some(path) = career::avatar(job, grow) {
                let avatar = dnf_pvf::equipment::Equipment::unregistered_avatar(
                    path.into(), &assets.pvf.read(path)?,
                )?.and_then(|item| item.avatar).context("missing growtype avatar")?;
                // 4B6A63..4B6A84 仅剑魂调用转职层残影，蓝拳 EQU 也有 spectrum，不能仅按字段存在启用。
                if (job, grow) == (0, 1)
                    && let Some([r, g, b, a, life]) = avatar.spectrum
                {
                    career_spectrum = Some(([r as u8, g as u8, b as u8, a as u8], life));
                }
                let declared = avatar.animation_jobs.get(dnf_pvf::equipment::JOBS[usize::from(job)])
                    .unwrap_or(&avatar.layers);
                ensure!(!declared.is_empty(), "empty growtype avatar {path}");
                let folder = path.rsplit_once('/').context("missing growtype directory")?.0;
                for layer in declared {
                    let lay = LayerDocument::parse(&assets.pvf.read(&layer.include)?)?;
                    let motion = lay.motion_at(motion_tag, &layer.folder, index)?;
                    // 转职 ANI 直接指定 IMG，无需普通时装的图号与调色板占位符。
                    layers.push((layer.priority, normalize(&format!("{folder}/{motion}")), [0; 2], 0x17));
                }
            }
        }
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
        let title = equipped
            .get(&10)
            .map(|item| Self::title_clip(assets, item))
            .transpose()?
            .flatten();
        let spectrum = equipped
            .get(&9)
            .and_then(|item| item.parameters.as_ref()?.spectrum)
            .filter(|(_, life)| *life > 0);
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
                // 没有声明图层时，装备仍参与战斗计算，不向 ANI 传入虚构的变化编号。
                if weapon.layers.is_empty() {
                    continue;
                }
                (weapon.variation.context("missing weapon variation")?, &weapon.layers)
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
                layers.push((priority, path, variation, slot));
            }
        }
        layers.sort_by_key(|layer| layer.0);
        // 主体最先插入，稳定排序后位于所有负层之后、所有同优先级的装备之前。
        let body_layer = layers.partition_point(|layer| layer.0 < 0);
        let mut paths = Vec::new();
        let mut weapon_layers = Vec::new();
        let mut weapon_priorities = Vec::new();
        let mut spectra = Vec::new();
        for (priority, path, variation, slot) in layers {
            if slot == 9 {
                weapon_priorities.push(priority);
                weapon_layers.push(paths.len());
            }
            let effect = match slot {
                9 => spectrum,
                0x17 => career_spectrum,
                _ => None,
            };
            if let Some((color, life)) = effect.filter(|(_, life)| *life > 0) {
                spectra.push(SpectrumLayer { slot, priority, index: paths.len(), color, life });
            }
            let path = assets.varied_animation(&normalize(&path), variation, &timing_path)?;
            paths.push(path);
        }
        Ok(Self {
            career,
            caption_height: height,
            body_layer,
            weapon_layers,
            weapon_priorities,
            title,
            spectra,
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

/// 实际称号和武器层离屏绘制，比较第一帧、同帧拖影与到期帧的像素。
#[cfg(test)]
#[test]
fn equipment_title_spectrum() -> Result<()> {
    use crate::{actor_view::Spectrum, canvas::Canvas, font::Font};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "character-resources.json",
        "appearance-resources.json",
        "job-resources.json",
    ] {
        assets.mount(name)?;
    }
    let mut font = Font::new(assets.font()?)?;
    let mut checked = 0;
    let mut unavailable = Vec::new();
    let mut loaded = std::collections::BTreeSet::new();
    let mut skipped = Vec::new();
    for (&id, item) in &assets.equipment()?.0 {
        if item.slot != 10
            || item
                .parameters
                .as_ref()
                .is_none_or(|p| p.custom_animation.is_empty())
        {
            continue;
        }
        checked += 1;
        let source = dnf_pvf::passive_object::relative(
            &item.path,
            &item.parameters.as_ref().unwrap().custom_animation[0],
        )?;
        let original = assets.animation(&source).ok();
        if let Some((path, _)) = AppearanceMotion::title_clip(&mut assets, item)? {
            if loaded.insert(path.clone()) {
                assets.game_animation(&path)?;
                let original = original.unwrap();
                let visual = assets.animation(&path)?;
                assert_eq!(original.frames.len(), visual.frames.len());
                for (before, frame) in original.frames.iter().zip(&visual.frames) {
                    assert_eq!(before.delay, frame.delay);
                    if let Some((image, index)) = &frame.image {
                        assets
                            .sprite(image, *index)
                            .with_context(|| format!("title {id} {path}"))?;
                    } else if let Some((_, index)) = before.image {
                        skipped.push((id, index));
                    }
                }
            }
        } else {
            unavailable.push(id);
        }
    }
    assert_eq!(checked, 193);
    assert_eq!(unavailable, [26032, 26495]);
    assert_eq!(
        skipped,
        [
            (26067, 15),
            (26067, 16),
            (26067, 17),
            (26067, 18),
            (26067, 19),
            (26119, 75),
            (26149, 20)
        ]
    );
    let row = |slot, item| dnf_protocol::Appearance {
        slot,
        item,
        look: 0,
        attribute: 0,
        enchant: 0,
    };
    let actor = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![row(9, 27082), row(10, 26001)],
    };
    let a = AppearanceMotion::load(&mut assets, &actor, "[waiting motion]")?;
    assert!(a.title.is_some());
    assert_eq!(a.spectra[0].color, [50, 20, 200, 200]);
    assert_eq!(a.spectra[0].life, 500);
    assert!(!a.weapon_layers.is_empty());
    let mut scene = Scene::from_document(
        "equipment",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    let point = [320, 320];
    a.add(&mut scene, &mut assets, &actor, point, false, false)?;
    a.draw_title(
        &mut scene,
        &mut assets,
        "test",
        point,
        a.caption_height,
        Some(100),
    )?;
    let mut canvas = Canvas::new(640, 480)?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    scene.spectra.insert(
        a.layers.len() - 1,
        Spectrum::new(&a, 0, [320, 320, 0], Some(1)).unwrap(),
    );
    let mut sample = |at| -> Result<_> {
        let mut canvas = Canvas::new(640, 480)?;
        scene.elapsed_ms = at;
        scene
            .spectra
            .values()
            .next()
            .unwrap()
            .draw(&scene, &mut assets, &mut canvas)?;
        Ok(canvas.pixels)
    };
    let initial = sample(0)?;
    let echo = sample(1)?;
    assert!(initial != echo);
    assert!(sample(1)? == echo);
    assert!(sample(501)? == initial);
    Ok(())
}

/// 用真实待机层检查 AD95AE 原帧与 AD95E5 火属性叠加的像素，撤销后应恢复原始颜色。
#[cfg(test)]
#[test]
fn enchant_weapon_layers() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_pvf::ui::Document;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("character-resources.json")?;
    assets.mount("appearance-resources.json")?;
    assets.mount("job-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let actor = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 1,
        pvp_grade: 0,
        appearance: Vec::new(),
    };
    let appearance = AppearanceMotion::load(&mut assets, &actor, "[waiting motion]")?;
    assert!(!appearance.weapon_layers.is_empty());
    assert!(!appearance.weapon_layers.contains(&appearance.body_layer));
    let mut scene = Scene::from_document(
        "equipment",
        Document {
            encoding: "utf-8-bom",
            controls: Vec::new(),
        },
        &mut assets,
    )?;
    appearance.add(&mut scene, &mut assets, &actor, [320, 240], false, false)?;
    let mut render = |overlay| -> Result<_> {
        for &index in &appearance.weapon_layers {
            scene.states[index].animation_overlay = overlay;
        }
        let mut canvas = Canvas::new(640, 480)?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        Ok(canvas.pixels)
    };
    let original = render(None)?;
    let tinted = render(Some((2, [255, 0, 0, 220])))?;
    assert!(original != tinted);
    assert!(
        original
            .iter()
            .zip(tinted)
            .all(|(&a, b)| a & 0xffff == b & 0xffff)
    );
    assert!(original == render(None)?);
    Ok(())
}
