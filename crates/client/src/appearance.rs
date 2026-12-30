//! 公共角色外观组合：从角色档案、服务端装备行、LAY 和 ANI 创建有序的独立播放实例。
use crate::{
    assets::{Assets, normalize},
    scene::Scene,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::Character;
pub(crate) mod career;
#[cfg(test)]
mod at_launcher_tests;
use dnf_pvf::{
    appearance::{EquipmentAppearance, LayerDocument},
    ui::{Control, Parameters},
};

pub use dnf_pvf::appearance::image_path;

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
    Team(i32, u8),
    Rank(i32),
}

/// 56BF90 和 +1D0 共用于酒馆与战斗。不从能否受击推断阵营，倒计时和复活保护时也有组号。
#[derive(Clone, Copy)]
pub(crate) struct PvpAppearance {
    actor: u16,
    group: u8,
    same_group: bool,
    team_battle: bool,
}

impl PvpAppearance {
    /// 4C97D8 取本机用户当前的角色，换队后重新比较双方组号。
    pub(crate) fn new(room: &dnf_protocol::pvp::PvpRoomInfo, viewer: u16, actor: u16) -> Result<Self> {
        let group = room.group(actor).context("missing PVP actor group")?;
        Ok(Self {
            actor,
            group,
            same_group: group == room.group(viewer).context("missing PVP viewer group")?,
            team_battle: room.team_battle(),
        })
    }

    /// 4BAE30、4C97DD 排除本人、同组角色和伪装的敌人。4C984C 按目标组号选择预载 1C 的图像。
    pub(crate) fn circle(self, player: &dnf_game::jobs::player::PlayerCharacter) -> Option<crate::town::GroundImage> {
        if !self.team_battle || self.same_group || self.group >= 4 || player.effects.camouflaged {
            return None;
        }
        let [x, y, _] = player.runtime.position();
        Some(crate::town::GroundImage {
            position: [x, y],
            alpha: 255,
            name: format!("pvp-team-circle-{}", self.actor),
            path: "interface/pvp.img",
            frame: 0x27 + i32::from(self.group),
            offset: [-63, -21],
        })
    }

    /// 4B4BE2 只隐藏异组伪装角色的姓名与等级。本机和同组玩家仍使用自己的阵营色。
    pub(crate) fn label(self, player: &dnf_game::jobs::player::PlayerCharacter) -> Option<PlayerLabel> {
        if !self.same_group && player.effects.camouflaged {
            return None;
        }
        let level = i32::from(player.runtime.level);
        Some(if self.team_battle {
            PlayerLabel::Team(level, self.group)
        } else {
            PlayerLabel::Level(level)
        })
    }
}

/// 4BBA60 使用同一份 43h 图集的 0、1 帧。裁剪右界从底图左端加一计算。
pub(crate) fn draw_monster_gauge(
    scene: &mut Scene,
    assets: &mut Assets,
    prefix: &str,
    [x, head]: [i32; 2],
    hp: crate::game_ui::GaugeValue,
) -> Result<()> {
    let base = assets.sprite(HEAD_GAUGE, 0)?;
    let position = [x - base.width as i32 / 2, head - 13];
    let height = base.height as i32;
    crate::layout::image(scene, assets, &format!("{prefix}-gauge-0"), HEAD_GAUGE, 0, position)?;
    let fill = crate::layout::image(scene, assets, &format!("{prefix}-gauge-1"), HEAD_GAUGE, 1, position)?;
    scene.set_image_clip(fill, Some([0, 0, hp.extent(69) + 1, height]))
}

const HEAD_GAUGE: &str = "interface/apcgage.img";

/// 4DA140 使用 apcgage 的两组底图与填充。返回 4E6D63 给姓名和气泡预留空间后的锚点。
pub(crate) fn draw_head_gauges(
    scene: &mut Scene,
    assets: &mut Assets,
    prefix: &str,
    [x, head]: [i32; 2],
    extent: impl Fn(usize, i32) -> i32,
) -> Result<[i32; 2]> {
    const IMAGE: &str = HEAD_GAUGE;
    for (slot, (frame, top)) in [(0, head - 22), (2, head - 18)].into_iter().enumerate() {
        let base = assets.sprite(IMAGE, frame)?;
        let fill = assets.sprite(IMAGE, frame + 1)?;
        let position = [x - base.width as i32 / 2, top];
        for index in [frame, frame + 1] {
            let id = crate::layout::image(
                scene, assets, &format!("{prefix}-gauge-{index}"), IMAGE, index, position,
            )?;
            if index != frame {
                let end = fill.trim[0] + extent(slot, fill.width as i32);
                scene.set_image_clip(id, Some([0, 0, end, base.height as i32]))?;
            }
        }
    }
    Ok([x, head - 9])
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
        PlayerLabel::Level(value) | PlayerLabel::Team(value, _) | PlayerLabel::Apc(value) => (format!("Lv.{value}"), None),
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
        // 4B5534 覆盖普通队伍颜色。BA74C6..BA74EF 交换红蓝后交给图形设备，文字参数低字节为红。
        rgba: match label {
            PlayerLabel::Team(_, 0) => 0xff0014ff_u32.to_le_bytes(),
            PlayerLabel::Team(_, 1) => 0xffffaf00_u32.to_le_bytes(),
            PlayerLabel::Apc(_) => [179, 179, 179, 255],
            _ if in_party => [255, 231, 0, 255],
            _ => [255; 4],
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
    priorities:Vec<i32>,
    pub(crate) body_layer: usize,
    weapon_attribute: u8,
    /// 6B46A0(0) 取 EQU 声明顺序的首层，需在 ADE670 按绘制层号重排之前保存。
    first_weapon_layer: Option<usize>,
    pub(crate) weapon_layers: Vec<usize>,
    pub(crate) weapon_priorities: Vec<i32>,
    pub(crate) spectra: Vec<SpectrumLayer>,
    title: Option<(String, [i32; 2])>,
    // 保留不含皮肤变化参数的主体动作路径，换装时仍能找到同一个动作。
    timing_path: String,
}

/// 单次装配的 CHR 与 LAY 原声明。装配完即释放，不跨角色、PVF 或换装保存动画状态。
pub(crate) struct AppearanceScripts {
    chr: String,
    declaration: dnf_pvf::character::Document,
    layers: std::collections::BTreeMap<String, LayerDocument>,
}

impl AppearanceScripts {
    /// 4C7E30 当前角色的全套动作共用同一个职业记录。
    pub(crate) fn load(assets: &Assets, character: &Character) -> Result<Self> {
        // 907CCA 将 [rest motion] 写入职业记录 +C10，4B3CA0 再装入预览对象 +1EC。
        let (chr, declaration) = dnf_pvf::character::Document::for_job(&assets.pvf, character.job)?;
        Ok(Self { chr, declaration, layers: Default::default() })
    }

    /// 以声明实际包含的路径为键，仍逐动作解析部位目录、标签和段号。
    fn layer(&mut self, assets: &Assets, path: &str) -> Result<&LayerDocument> {
        use std::collections::btree_map::Entry;
        Ok(match self.layers.entry(path.to_owned()) {
            Entry::Occupied(slot) => slot.into_mut(),
            Entry::Vacant(slot) => slot.insert(LayerDocument::parse(&assets.pvf.read(path)?)?),
        })
    }

    /// 4C7E30 的活动角色按全局隐藏层 ID 过滤；预览仍使用 4B43B0 的部位交集。
    pub(crate) fn motion(&mut self, assets: &mut Assets, character: &Character,
        tag: &str, index: Option<usize>) -> Result<AppearanceMotion> {
        AppearanceMotion::load_combination(assets, character, tag, index, true, self)
    }
}

impl AppearanceMotion {
    /// 7460DE 直接绑定的变身主体和发光层共用第一层的帧号，不叠加角色穿戴。
    pub(crate) fn independent(layers: &[String]) -> Self {
        Self {
            career: None,
            caption_height: 0,
            layers: layers.to_vec(),
            priorities: (0..layers.len() as i32).collect(),
            body_layer: 0,
            weapon_attribute: 0,
            first_weapon_layer: None,
            weapon_layers: Vec::new(),
            weapon_priorities: Vec::new(),
            spectra: Vec::new(),
            title: None,
            timing_path: layers[0].clone(),
        }
    }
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
        Self::add_facing_preview(scene, assets, character, name, rect, false)
    }

    /// 以裁剪窗口中线镜像所有穿戴层，锚点与职业偏移一起翻转，奇数宽时补足半像素取整差。
    pub(crate) fn add_facing_preview(
        scene: &mut Scene,
        assets: &mut Assets,
        character: &Character,
        name: &str,
        rect: [i32; 4],
        mirrored: bool,
    ) -> Result<()> {
        // 原 4B4212..4B429D 的职业顺序；位置属于预览消费者，不是城镇或动作的通用身高。
        const OFFSETS: [[i32; 2]; 6] =
            [[-10, 92], [2, 91], [-3, 120], [0, 76], [-11, 102], [0, 109]];
        let mut offset = *OFFSETS
            .get(usize::from(character.job))
            .context("preview job outside native offset table")?;
        let motion = assets.portrait_motion(character)?;
        if mirrored {
            offset[0] = rect[2] % 2 - offset[0];
        }
        let first = scene.document().controls.len();
        motion.draw_preview_rect(scene, assets, character.slot, name, rect, offset)?;
        if mirrored {
            let end = scene.document().controls.len();
            scene.mirrored_animations.extend(first..end);
        }
        Ok(())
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
        let mut source = AppearanceScripts::load(assets, character)?;
        Self::load_combination(assets, character, motion_tag, index, false, &mut source)
    }
    /// 4C7E30 的活动角色按全局隐藏层 ID 过滤；预览仍使用 4B43B0 的部位交集。
    #[cfg(test)]
    pub(crate) fn load_runtime_at(assets:&mut Assets,character:&Character,motion_tag:&str,index:Option<usize>)->Result<Self> {
        AppearanceScripts::load(assets, character)?.motion(assets, character, motion_tag, index)
    }
    /// 公共 EQU/LAY 展开只区分已证实的两种隐藏消费者，其余选层、变化和时钟保持相同。
    fn load_combination(assets:&mut Assets,character:&Character,motion_tag:&str,index:Option<usize>,runtime:bool,source:&mut AppearanceScripts)->Result<Self> {
        let chr = &source.chr;
        let declaration = &source.declaration;
        let motion = declaration
            .motion(motion_tag, index)?
            .context("CHR motion missing")?;
        // 参考服默认行的线槽号不总是 EQU 类型。先按 PVF 建立默认部位，再用实际穿戴覆盖。
        assets.mount("default-weapon-resources.json")?;
        let catalog = assets.equipment()?;
        let mut equipped = std::collections::BTreeMap::new();
        let mut weapon_attribute = 0;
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
            // 4B89C0 按实际装备部位保存属性。外观替换只改变图层，等级仍取穿戴行。
            if item.slot == 9 {
                weapon_attribute = row.attribute;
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
        let mut hidden_runtime=std::collections::BTreeSet::new();
        let mut career = (character.grow_type() != 0).then_some((character.job, character.grow_type()));
        for avatar in equipped.values().filter_map(|v| v.avatar.as_ref()) {
            hidden_runtime.extend(avatar.hide_layer.iter().copied());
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
            dnf_pvf::character::resolve_path(chr, motion)?.context("CHR rest motion empty")?;
        // 4B41EE → AD61F0(frame 0, top, true)：姓名高度取主体首帧墨迹顶边，不写死职业身高。
        let rest_motion = declaration
            .motion("[rest motion]", None)?
            .context("CHR rest motion missing")?;
        let rest_path = dnf_pvf::character::resolve_path(chr, rest_motion)?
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
                // 4B6A63 城镇的剑魂与 75A950 地下城的离手蓝拳都从转职 EQU 取颜色和寿命。
                // 动画装配时保存原值，是否采样由当前场景和角色的持械状态决定。
                if matches!((job, grow), (0, 1) | (4, 2))
                    && let Some([r, g, b, a, life]) = avatar.spectrum
                {
                    career_spectrum = Some(([r as u8, g as u8, b as u8, a as u8], life));
                }
                let declared = avatar.animation_jobs.get(dnf_pvf::equipment::JOBS[usize::from(job)])
                    .unwrap_or(&avatar.layers);
                ensure!(!declared.is_empty(), "empty growtype avatar {path}");
                let folder = path.rsplit_once('/').context("missing growtype directory")?.0;
                for layer in declared {
                    let lay = source.layer(assets, &layer.include)?;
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
                let declaration = source.layer(assets, &layer.include)?;
                let priority = if layer.priority == 0 {
                    declaration.layer
                } else {
                    layer.priority
                };
                if if runtime {hidden_runtime.contains(&priority)} else {hidden.contains(&(slot,priority))} {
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
        let weapon_priority = layers.iter().find(|layer| layer.3 == 9).map(|layer|layer.0);
        layers.sort_by_key(|layer| layer.0);
        // 主体最先插入，稳定排序后位于所有负层之后、所有同优先级的装备之前。
        let body_layer = layers.partition_point(|layer| layer.0 < 0);
        let mut paths = Vec::new();
        let mut priorities=Vec::new();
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
            priorities.push(priority);
            paths.push(path);
        }
        Ok(Self {
            career,
            caption_height: height,
            body_layer,
            weapon_attribute,
            first_weapon_layer: weapon_priority.and_then(|p|weapon_layers.iter().copied().find(|&n|priorities[n]==p)),
            weapon_layers,
            weapon_priorities,
            title,
            spectra,
            layers: paths,
            priorities,
            timing_path,
        })
    }
    /// 4C6F50/4DBE80 的临时 EQU 复用同一资源选择与 4DBD90 缓存，ADE670 同层号后插。
    pub(crate) fn with_temporary_equipment(&self,assets:&mut Assets,equipment:&dnf_game::character::temporary_equipment::TemporaryEquipment,
        motion:dnf_game::character::motion_player::BodyMotion)->Result<Self> {
        let mut extra=Vec::new();
        for (priority,part,variation,path,_) in equipment.layers(motion) {
            let path=assets.varied_animation(path,variation,&self.timing_path)?;
            extra.push((priority,path,part==9));
        }
        Ok(self.merge_layers(extra).0)
    }

    /// ADE670 按层号稳定插入。返回新插入项下标供调用者绑定各自时钟，同时同步主体、武器和残影索引。
    pub(crate) fn merge_layers(&self, extra:Vec<(i32,String,bool)>)->(Self,Vec<usize>) {
        if extra.is_empty() {return (self.clone(),Vec::new());}
        let mut entries=self.layers.iter().enumerate().map(|(i,path)|
            (self.priorities[i],i,path.clone(),self.weapon_layers.contains(&i))).collect::<Vec<_>>();
        for (priority,path,weapon) in extra {entries.push((priority,entries.len(),path,weapon));}
        entries.sort_by_key(|entry|entry.0);
        let mut result=self.clone();
        let mut remap=vec![0;entries.len()];
        result.layers.clear();result.priorities.clear();result.weapon_layers.clear();result.weapon_priorities.clear();
        for (index,(priority,old,path,weapon)) in entries.into_iter().enumerate() {
            remap[old]=index;
            result.layers.push(path);result.priorities.push(priority);
            if weapon {result.weapon_layers.push(index);result.weapon_priorities.push(priority);}
        }
        result.body_layer=remap[self.body_layer];
        result.first_weapon_layer=self.first_weapon_layer.map(|n|remap[n]);
        for spectrum in &mut result.spectra {spectrum.index=remap[spectrum.index];}
        (result,remap.split_off(self.layers.len()))
    }
    /// 711232 → AD8030 只复制武器层的图像，保留目标 ANI 的锚点、延迟和其他图形参数。
    pub(crate) fn weapon_frame(&self, assets:&mut Assets, frame:usize)->Result<Option<((String,i32),Option<u8>)>> {
        let Some(i)=self.first_weapon_layer else {return Ok(None)};
        let clip=assets.animation(&self.layers[i])?;
        Ok(clip.frames.get(frame).and_then(|f|f.image.clone()).map(|image|
            (image,(self.weapon_attribute >> 1 != 0).then_some(self.weapon_attribute))))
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
        // 4B7F92、4C7EA0 逐个绑定武器 ANI，重排时只继承播放器时间，不继承旧装备的光晕。
        if self.weapon_attribute >> 1 != 0 {
            for &layer in &self.weapon_layers {
                scene.states[first + layer].weapon_attribute = Some(self.weapon_attribute);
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
    let mut canvas = Canvas::desktop()?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    scene.spectra.insert(
        a.layers.len() - 1,
        Spectrum::new(&a, 0, [320, 320, 0], Some(1)).unwrap(),
    );
    let mut sample = |at| -> Result<_> {
        let mut canvas = Canvas::desktop()?;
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
        let mut canvas = Canvas::desktop()?;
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

/// 对照战斗同步和公共游戏时钟，核验低档关闭、镜像、元素共存及局部重绘。
#[cfg(test)]
#[test]
fn upgrade_weapon_layers() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in ["character", "appearance", "job"] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let actor = Character {
        slot: 0, name: String::new(), job: 0, growth: 0, level: 60, pvp_grade: 0,
        appearance: vec![dnf_protocol::Appearance {
            slot: 9, item: 27000, look: 0, attribute: 25, enchant: 0,
        }],
    };
    let motion = AppearanceMotion::load(&mut assets, &actor, "[waiting motion]")?;
    assert!(!motion.weapon_layers.is_empty());
    let mut retained = Canvas::desktop()?;
    for left in [false, true] {
        let mut scene = Scene::from_document(
            "equipment",
            dnf_pvf::ui::Document { encoding: "utf-8-bom", controls: vec![] },
            &mut assets,
        )?;
        motion.add(&mut scene, &mut assets, &actor, [320, 240], true, left)?;
        scene.advance(217);
        let mut clock = dnf_game::animation::CNRDAnimation::new(
            assets.game_animation(&motion.timing_path)?, 0,
        )?;
        clock.advance(217)?;
        let mut draw = |scene: &mut Scene, grade| -> Result<_> {
            assets.options.game.0[3] = grade;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut direct = Canvas::desktop()?;
            scene.render_frame(&mut assets, &mut font, &mut direct)?;
            assert!(direct.pixels == retained.pixels);
            Ok(direct.pixels)
        };
        let plain = draw(&mut scene, 0)?;
        let aura = draw(&mut scene, 1)?;
        assert!(plain != aura);
        for &layer in &motion.weapon_layers {
            scene.sync_game_animation(scene.id(layer)?, &clock, left, 1.)?;
            assert_eq!(scene.states[layer].animation.as_ref().unwrap().elapsed_ms, 217);
        }
        assert!(draw(&mut scene, 2)? == aura);
        for &layer in &motion.weapon_layers {
            scene.states[layer].animation_overlay = Some((2, [255, 0, 0, 220]));
        }
        let both = draw(&mut scene, 1)?;
        assert!(both != aura && both != draw(&mut scene, 0)?);
        for &layer in &motion.weapon_layers {
            scene.states[layer].animation_overlay = None;
            scene.states[layer].weapon_attribute = None;
        }
        assert!(draw(&mut scene, 2)? == plain);
    }
    Ok(())
}

/// 4BBA60 的头顶单槽只用 0/1 帧，空血、半血、满血和两侧出界都要逐像素对照。
#[cfg(test)]
#[test]
fn monster_overhead_gauge_canvas() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::GaugeValue};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("apc-gauge-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let base = assets.sprite(HEAD_GAUGE, 0)?;
    let fill = assets.sprite(HEAD_GAUGE, 1)?;
    for (x, hp, width) in [(100, 0, 1), (100, 50, 35), (100, 100, 70), (-107, 80, 56), (746, 20, 14)] {
        let mut scene = Scene::from_document("monster", dnf_pvf::ui::Document {
            encoding: "utf-8-bom", controls: vec![],
        }, &mut assets)?;
        scene.mobile_wide = true;
        let mut expected = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut expected)?;
        draw_monster_gauge(&mut scene, &mut assets, "mob", [x, 100],
            GaugeValue { current: hp, maximum: 100 })?;
        assert!(scene.find_all("mob-gauge-2").is_empty());
        let left = expected.ime_origin_x() + x - base.width as i32 / 2;
        expected.sprite(&base, left, 87);
        expected.clip(Some([left, 0, width, 480]));
        expected.sprite(&fill, left, 87);
        let mut actual = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut actual)?;
        assert!(actual.pixels == expected.pixels, "x={x} hp={hp}");
    }
    Ok(())
}
