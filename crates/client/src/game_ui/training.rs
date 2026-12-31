//! 修炼道场为项目扩展。布局、文案以两张参考图为准，控件与素材取自现有窗口。
use crate::global::window::SetEnableControl;
use dnf_game::global::object::IsBoss;
use super::window;
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{ControlId, Item, Scene},
};
use anyhow::{Context, Result};
use dnf_game::character::active_status::ActiveStatus;
use dnf_protocol::dungeon::MapMonster;
use dnf_pvf::{
    monster::MonsterDocument,
    ui::{
        Control, Parameters,
        parameters::{ComboBox, ListBox, RadioOption},
    },
};

pub(crate) const TITLE: &str = "修炼道场";
pub(crate) const MASTER: u32 = 6;
// dungeon.lst 的月光酒馆、洛兰、城主宫殿、布万加的修炼场。
const DUNGEONS: [u16; 4] = [140, 1, 15, 141];

struct Venue {
    name: String,
    image: String,
    origin: [i32; 2],
    map_id: u16,
}
const INITIAL_TARGETS: [u16; 5] = [1, 2, 12, 5001, 9];
// 练习加成按用户指定档位同时作用于组内全部属性，零为不增加。
const ATTRIBUTES: [(&str, &str, i32, usize, &str); 3] = [
    ("primary", "四维属性", 250, 4, ""),
    ("element", "所有属性强化", 25, 4, ""),
    ("speed", "所有速度", 20, 5, "%"),
];
const RANK: [&str; 3] = ["普通", "精英怪", "领主"];
const KIND: [u8; 3] = [0, 1, 3];
const GOLD: [u8; 4] = [255, 210, 106, 255];
const IVORY: [u8; 4] = [237, 226, 201, 255];
const MUTED: [u8; 4] = [182, 170, 148, 255];
const SURFACE: &str = "interface/community.img";

struct Target {
    id: u16,
    kind: u8,
    name: String,
    face: Option<(String, i32)>,
}

/// 窗口在地图切换时保留选择，只有应用场景后才切图。
pub(crate) struct Training {
    previews: Vec<Venue>,
    targets: Vec<Target>,
    pub expanded: bool,
    pub conditions: bool,
    pub analysis: bool,
    pub map: usize,
    pub monster: usize,
    pub level: u8,
    pub rank: usize,
    pub health: usize,
    pub state: usize,
    pub reaction: usize,
    pub counter: bool,
    pub armor: bool,
    pub boosts: [usize; 3],
    pub status: Option<ActiveStatus>,
    pub hp: usize,
    pub mp: usize,
    pub cooldown: bool,
    pub critical: bool,
    pub accuracy: bool,
    pub shortcuts: bool,
    pub mode: usize,
    pub limit: usize,
}

impl Training {
    /// 读取已打包地图预览和 MOB 的本地化名称、头像。
    pub fn load(
        assets: &mut Assets,
        maps: &dnf_game::dungeon::MapCatalog,
        level: u8,
    ) -> Result<Self> {
        use dnf_protocol::dungeon::DungeonInfo;
        use dnf_pvf::town::dungeon::DungeonScript;
        assets.mount("town-area-resources.json")?;
        assets.mount("dungeon-monster-hud.json")?;
        let previews = DUNGEONS
            .into_iter()
            .map(|id| {
                let script = DungeonScript::load(&assets.pvf, id.into())?;
                let maze = script.mazes.first().context("missing practice maze")?;
                let start = *maze.start_map.first().context("missing practice start")?;
                let boss = maze.boss_map.first().context("missing practice boss")?;
                let info = DungeonInfo {
                    dungeon_index: id,
                    dungeon_difficulty: 0,
                    maze_index: 0,
                    boss_position: boss.map(|v| v as u8),
                    seal_door_position: Default::default(),
                };
                let map_id = *maps
                    .initial_maps(&info, maze, start)?
                    .first()
                    .context("missing practice map")?;
                let (pos, image) = script.worldmap_info.context("missing practice bubble")?;
                Ok(Venue {
                    name: assets
                        .script_text(script.name.as_ref().context("missing practice name")?)?,
                    image,
                    origin: pos[1],
                    map_id,
                })
            })
            .collect::<Result<_>>()?;
        let paths = MonsterDocument::paths(&assets.pvf)?;
        let mut types = maps.training_targets()?;
        let mut rows = INITIAL_TARGETS
            .map(|id| (id, types.remove(&id).unwrap_or(0)))
            .to_vec();
        let mut extra = types.into_iter().collect::<Vec<_>>();
        extra.sort_by_key(|&(id, kind)| (std::cmp::Reverse(kind), id));
        rows.extend(extra);
        let mut targets = Vec::with_capacity(rows.len());
        for (id, kind) in rows {
            let (_, mob) = MonsterDocument::load(&assets.pvf, &paths, id)
                .with_context(|| format!("training MOB {id}"))?;
            let name = assets.script_text(&mob.name()?)?;
            targets.push(Target {
                id,
                kind,
                name,
                face: mob.face()?,
            });
        }
        // 同名怪物可能属于不同的副本或阶段，保留原名并用 monster.lst 的编号区分。
        let mut counts = std::collections::BTreeMap::new();
        for target in &targets {
            *counts.entry(target.name.clone()).or_insert(0usize) += 1;
        }
        for target in &mut targets {
            if counts[&target.name] > 1 {
                target.name.push_str(&format!(" ({})", target.id));
            }
        }
        Ok(Self {
            previews,
            targets,
            expanded: true,
            conditions: false,
            analysis: false,
            map: 0,
            monster: 0,
            level,
            rank: 0,
            health: 0,
            state: 0,
            reaction: 0,
            counter: false,
            armor: false,
            boosts: [0; 3],
            status: None,
            hp: 0,
            mp: 0,
            cooldown: false,
            critical: false,
            accuracy: false,
            shortcuts: true,
            mode: 0,
            limit: 0,
        })
    }

    /// 换模板时带出地图对应的级别，玩家仍可在下次召唤前改选。
    pub(crate) fn choose_monster(&mut self, index: usize) {
        self.monster = index;
        self.rank = match self.targets[index].kind {
            kind if IsBoss(kind) => 2,
            kind if dnf_game::combat::is_mob_champion(kind) => 1,
            _ => 0,
        };
    }

    /// 离屏检查覆盖全部真实下拉项及其模型，而非另建测试用怪物表。
    #[cfg(test)]
    pub(crate) fn target_rows(&self) -> Vec<(u16, u8, String)> {
        self.targets
            .iter()
            .map(|t| (t.id, t.kind, t.name.clone()))
            .collect()
    }

    /// 地图列表下标只供窗口使用，装图使用原 map.lst 编号。
    pub fn map_id(&self) -> u16 {
        self.previews[self.map].map_id
    }

    /// 点击召唤时复制选择，使用原来的普通、精英和领主类型。
    pub fn target(&self, uid: u16) -> MapMonster {
        MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: uid,
            monster_index: self.targets[self.monster].id,
            monster_level: self.level,
            monster_type: if self.rank == 1
                && dnf_game::combat::is_super_champion(self.targets[self.monster].kind)
            {
                self.targets[self.monster].kind
            } else {
                KIND[self.rank]
            },
            is_box_monster: 0,
            box_index: 0,
        }
    }

    /// 召唤时将被击条件复制给当前目标。
    pub fn conditions(&self) -> dnf_game::dungeon::battle::TrainingTarget {
        use dnf_game::dungeon::battle::{TrainingReaction, TrainingTarget};
        TrainingTarget {
            fixed: self.state == 1,
            ungrabbable: self.state == 2,
            unlimited_hp: self.health == 4,
            counter: self.counter,
            armor: self.armor,
            critical: self.critical,
            accurate: self.accuracy,
            reaction: [
                TrainingReaction::Normal,
                TrainingReaction::Airborne,
                TrainingReaction::Down,
            ][self.reaction],
        }
    }

    /// 无限生命也按模板满血入场。
    pub fn health_percent(&self) -> u8 {
        [100, 75, 50, 25, 100][self.health]
    }

    /// 角色固定生命或魔法值按当前最大值换算。
    pub fn gauge_value(maximum: i32, option: usize) -> i32 {
        (i64::from(maximum) * [100, 100, 75, 50, 25][option] / 100).max(1) as i32
    }

    /// 除默认值外，四维及属强各四档，攻速、移速、施放速度共用五档。
    pub fn bonuses(&self) -> [i32; 3] {
        std::array::from_fn(|i| ATTRIBUTES[i].2 * self.boosts[i] as i32)
    }

    /// 采用原状态顺序和原词条。加速、祝福是增益，属性变化没有通用持续参数。
    pub fn ailments() -> impl Iterator<Item = ActiveStatus> {
        ActiveStatus::ALL.into_iter().filter(|k| {
            !matches!(
                k,
                ActiveStatus::Haste | ActiveStatus::Bless | ActiveStatus::Element
            )
        })
    }

    /// 只使用项目现有基本组合框，超过八行时保留滚动条。
    fn list(
        scene: &mut Scene,
        assets: &mut Assets,
        key: &str,
        [x, y, width]: [i32; 3],
        options: impl IntoIterator<Item = impl Into<String>>,
        choice: usize,
    ) -> Result<ControlId> {
        let items: Vec<_> = options
            .into_iter()
            .enumerate()
            .map(|(i, t)| Item {
                text: t.into(),
                value: i as i64,
                enabled: true,
            })
            .collect();
        let id = scene.add_control(
            Control::new(
                format!("training:{key}"),
                [x, y],
                Parameters::BasicComboBox(ComboBox {
                    list: ListBox {
                        width,
                        rows: items.len().min(if key == "monster" { 16 } else { 8 }) as i32,
                        alignment: 0,
                        scroll_bar: items.len() > 8,
                        selection: -1,
                    },
                    editable: false,
                    max_units: 0,
                }),
            )?,
            assets,
        )?;
        scene.set_items(id, items)?;
        scene.set_selection(id, choice as i32)?;
        Ok(id)
    }

    /// 复选框把相邻文字计入点击范围。
    fn check(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        key: &str,
        label: &str,
        [x, y]: [i32; 2],
        checked: bool,
    ) -> Result<()> {
        let id = scene.add_control(
            Control::new(
                format!("training:{key}"),
                [x, y],
                Parameters::BasicCheckBox { checked },
            )?,
            assets,
        )?;
        scene.set_size(id, [font.width(label)? + 18, 16])?;
        layout::text(
            scene,
            assets,
            font,
            &format!("training:{key}-label"),
            label,
            [x + 17, y + 1, 110, 16],
            if checked { GOLD } else { IVORY },
        )?;
        Ok(())
    }

    /// 基本选项共用环境设置的单选按钮，文字保持项目原字体。
    fn radio(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        key: &str,
        [x, y, step]: [i32; 3],
        values: [&str; 3],
        selection: usize,
    ) -> Result<()> {
        let mut options = Vec::new();
        for (i, label) in values.into_iter().enumerate() {
            let dx = i as i32 * step;
            options.push(RadioOption {
                position: [dx, 0],
                frames: [40, 40, 41, -1],
            });
            layout::text(
                scene,
                assets,
                font,
                &format!("training:{key}-{i}"),
                label,
                [x + dx + 17, y + 1, step - 15, 16],
                if selection == i { GOLD } else { MUTED },
            )?;
        }
        scene.add_control(
            Control::new(
                format!("training:{key}"),
                [x, y],
                Parameters::RadioButton {
                    path: "interface/option/option.img".into(),
                    options,
                    selection: selection as i32,
                },
            )?,
            assets,
        )?;
        Ok(())
    }

    /// 以窗口原点为准排版，桌面和触屏沿用同一组逻辑坐标。
    pub fn draw(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        let (x, y) = (14, 39);
        if !self.expanded {
            // 以宽屏可见右边界为锚点，留出场景标题所在的第一行。
            let view = scene.screen_view();
            let width = assets.sprite(layout::COMMON, 90)?.canvas[0];
            layout::button(
                scene,
                assets,
                font,
                "training:open",
                "练习设置",
                [view.left + view.width - width - 10, 25],
                90,
            )?;
            return Ok(());
        }
        let mut frame = window::frame_at(
            scene,
            assets,
            font,
            [x, y],
            false,
            window::FrameStyle {
                name: "training",
                cells: [51, 17],
                accessory: 7,
                title: TITLE,
            },
            true,
            None,
        )?;
        for (key, label, dx, w) in [
            ("scene", "修炼场设置", 2, 186),
            ("enemy", "怪物设置", 194, 171),
            ("actor", "角色设置", 371, 239),
        ] {
            layout::panel(
                scene,
                assets,
                &format!("training:{key}"),
                [x + dx, y + 18, w, 167],
                SURFACE,
                26,
            )?;
            layout::text(
                scene,
                assets,
                font,
                &format!("training:{key}-title"),
                label,
                [x + dx + 9, y + 22, w - 18, 16],
                GOLD,
            )?;
        }
        // 选图第零帧还包含指向世界地图的引线，只显示 [worldmap info] 第二个锚点所在的气泡。
        let venue = &self.previews[self.map];
        let [sx, sy] = venue.origin;
        let preview = layout::image(
            scene,
            assets,
            "training:preview",
            &venue.image,
            0,
            [x + 11 - sx, y + 42 - sy],
        )?;
        scene.set_image_clip(preview, Some([sx, sy, 168, 63]))?;
        Self::list(
            scene,
            assets,
            "map",
            [x + 11, y + 117, 167],
            self.previews.iter().map(|v| &v.name),
            self.map,
        )?;
        layout::button(
            scene,
            assets,
            font,
            "training:apply",
            "应用地下城设置",
            [x + 46, y + 148],
            66,
        )?;
        let target = &self.targets[self.monster];
        if let Some((path, index)) = &target.face {
            let [w, h] = assets.sprite(path, *index)?.canvas;
            let id = layout::image(
                scene,
                assets,
                "training:face",
                path,
                *index,
                [x + 205, y + 47],
            )?;
            let k = 32. / w.max(h) as f32;
            scene.set_image_scale(id, [0, 0], [k, k])?;
        }
        let target_list = Self::list(
            scene,
            assets,
            "monster",
            [x + 243, y + 42, 114],
            self.targets.iter().map(|t| &t.name),
            self.monster,
        )?;
        scene.states[target_list.index()].expanded_list_width = Some(246);
        Self::list(
            scene,
            assets,
            "level",
            [x + 243, y + 66, 114],
            (1..=60).map(|v| format!("Lv.{v}")),
            usize::from(self.level) - 1,
        )?;
        Self::list(
            scene,
            assets,
            "rank",
            [x + 202, y + 94, 68],
            RANK,
            self.rank,
        )?;
        Self::list(
            scene,
            assets,
            "health",
            [x + 274, y + 94, 83],
            ["HP 100%", "HP 75%", "HP 50%", "HP 25%", "生命值无限"],
            self.health,
        )?;
        let mut statuses = vec!["异常状态设置".to_string()];
        let mut selected = 0;
        for kind in Self::ailments() {
            if self.status == Some(kind) {
                selected = statuses.len();
            }
            statuses.push(
                assets
                    .strings
                    .get(&(0x149d + kind as i32))
                    .context("missing status name")?
                    .clone(),
            );
        }
        Self::list(
            scene,
            assets,
            "status",
            [x + 202, y + 118, 155],
            statuses,
            selected,
        )?;
        layout::button(
            scene,
            assets,
            font,
            "training:conditions",
            "怪物被击条件设置",
            [x + 231, y + 148],
            66,
        )?;
        for (key, label, dx, value) in [("hp", "HP", 380, self.hp), ("mp", "MP", 495, self.mp)] {
            Self::list(
                scene,
                assets,
                key,
                [x + dx, y + 40, 106],
                ["设置", "100%", "75%", "50%", "25%"].map(|s| format!("{label}  {s}")),
                value,
            )?;
        }
        for (i, (key, label, step, count, unit)) in ATTRIBUTES.into_iter().enumerate() {
            let choices = (0..=count).map(|n| {
                if n == 0 {
                    label.to_owned()
                } else {
                    format!("{label} +{}{unit}", n as i32 * step)
                }
            });
            Self::list(
                scene,
                assets,
                key,
                [x + 380, y + 66 + i as i32 * 25, 221],
                choices,
                self.boosts[i],
            )?;
        }
        Self::check(
            scene,
            assets,
            font,
            "critical",
            "暴击率 100%",
            [x + 380, y + 145],
            self.critical,
        )?;
        Self::check(
            scene,
            assets,
            font,
            "accuracy",
            "命中率 100%",
            [x + 495, y + 145],
            self.accuracy,
        )?;
        Self::check(
            scene,
            assets,
            font,
            "cooldown",
            "无冷却",
            [x + 380, y + 163],
            self.cooldown,
        )?;
        Self::check(
            scene,
            assets,
            font,
            "shortcuts",
            "使用快捷键",
            [x + 495, y + 163],
            self.shortcuts,
        )?;
        Self::radio(
            scene,
            assets,
            font,
            "mode",
            [x + 7, y + 197, 63],
            ["普通", "计时器", "定时器"],
            self.mode,
        )?;
        let limit = Self::list(
            scene,
            assets,
            "limit",
            [x + 194, y + 194, 76],
            ["30 秒", "60 秒", "120 秒"],
            self.limit,
        )?;
        scene.states[limit.index()].grey_disabled_combo = true;
        SetEnableControl(scene, limit, !(self.mode != 2))?;
        for (key, label, dx) in [
            ("summon", "召唤 (Ins)", 280),
            ("clear", "清除 (Del)", 364),
            ("analysis", "伤害分析", 448),
            ("return", "返回城镇", 532),
        ] {
            layout::button(
                scene,
                assets,
                font,
                &format!("training:{key}"),
                label,
                [x + dx, y + 192],
                90,
            )?;
        }
        if self.conditions {
            self.draw_conditions(scene, assets, font, [x + 129, y + 221])?;
            frame.size[1] += 124;
        }
        frame.finish(scene, 0, true)?;
        Ok(())
    }

    /// 被击条件与主窗共享输入焦点，避免重绘时丢失鼠标按下状态。
    fn draw_conditions(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        layout::panel(
            scene,
            assets,
            "training:hit-panel",
            [x, y, 296, 124],
            layout::COMMON,
            97,
        )?;
        for (i, (key, label, items, selected)) in [
            ("state", "状态", ["基本", "固定型", "无法抓取"], self.state),
            ("reaction", "判定", ["基本", "浮空", "倒地"], self.reaction),
            ("kind", "级别", RANK, self.rank),
            ("other", "其他", [""; 3], 0),
        ]
        .into_iter()
        .enumerate()
        {
            let top = y + 15 + i as i32 * 27;
            layout::text(
                scene,
                assets,
                font,
                &format!("training:hit-{key}"),
                label,
                [x + 16, top + 1, 40, 15],
                IVORY,
            )?;
            if i < 3 {
                Self::radio(scene, assets, font, key, [x + 62, top, 73], items, selected)?;
            } else {
                Self::check(
                    scene,
                    assets,
                    font,
                    "counter",
                    "破招",
                    [x + 62, top],
                    self.counter,
                )?;
                Self::check(
                    scene,
                    assets,
                    font,
                    "armor",
                    "霸体护甲",
                    [x + 135, top],
                    self.armor,
                )?;
            }
        }
        Ok(())
    }
}

/// 保留回放和窗口共用的一次操作，键盘与按钮最终使用同一分派。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    Apply,
    Summon,
    Clear,
    Return,
    Refresh,
}

/// 从实际命中报告累计显示伤害，生命值无限时也保留攻击原值。
#[derive(Default, Clone, Copy, serde::Serialize)]
pub(crate) struct Analysis {
    pub damage: u64,
    pub hits: u64,
    pub peak: i32,
    pub critical: u64,
}

impl Analysis {
    /// 练习统计只累计已派发的正伤害报告，伤害数字和生命报告使用同一份正文。
    pub(crate) fn record(&mut self, p: dnf_protocol::peer::HpDamagePacket) {
        if p.damage <= 0 {return;}
        self.hits += 1;
        self.critical += u64::from(p.critical);
        self.damage += p.damage as u64;
        self.peak = self.peak.max(p.damage);
    }
}

impl Training {
    /// 联动主窗和子窗的级别。选择的值只在下一次召唤时复制给怪物。
    pub fn event(&mut self, e: &crate::scene::UiEvent) -> Option<Action> {
        use crate::scene::EventKind::*;
        let key = e.name.strip_prefix("training:")?;
        match &e.kind {
            Clicked => match key {
                "apply" => return Some(Action::Apply),
                "summon" => return Some(Action::Summon),
                "clear" => return Some(Action::Clear),
                "return" => return Some(Action::Return),
                "open" => self.expanded = true,
                "close" => {
                    self.conditions = false;
                    self.expanded = false;
                }
                "conditions" => {
                    self.conditions = !self.conditions;
                    self.analysis = false;
                }
                "analysis" => {
                    self.analysis = !self.analysis;
                    self.conditions = false;
                }
                _ => return None,
            },
            Selection(value) => {
                let n = usize::try_from(*value).ok()?;
                if let Some(index) = ATTRIBUTES.iter().position(|a| a.0 == key) {
                    if n > ATTRIBUTES[index].3 {
                        return None;
                    }
                    self.boosts[index] = n;
                    return Some(Action::Refresh);
                }
                match key {
                    "map" if n < self.previews.len() => self.map = n,
                    "monster" if n < self.targets.len() => self.choose_monster(n),
                    "level" if n < 60 => self.level = n as u8 + 1,
                    "rank" | "kind" if n < RANK.len() => self.rank = n,
                    "health" if n < 5 => self.health = n,
                    "status" => {
                        self.status = if n == 0 {
                            None
                        } else {
                            Some(Self::ailments().nth(n - 1)?)
                        }
                    }
                    "state" if n < 3 => self.state = n,
                    "reaction" if n < 3 => self.reaction = n,
                    "hp" if n < 5 => self.hp = n,
                    "mp" if n < 5 => self.mp = n,
                    "mode" if n < 3 => self.mode = n,
                    "limit" if n < 3 => self.limit = n,
                    _ => return None,
                }
            }
            Checked(value) => match key {
                "counter" => self.counter = *value,
                "armor" => self.armor = *value,
                "critical" => self.critical = *value,
                "accuracy" => self.accuracy = *value,
                "shortcuts" => self.shortcuts = *value,
                "cooldown" => self.cooldown = *value,
                _ => return None,
            },
            _ => return None,
        }
        Some(Action::Refresh)
    }

    /// 对应截图中定时器的限制时间，时间从第一只新怪物入场开始。
    pub fn limit_ms(&self) -> u64 {
        [30, 60, 120][self.limit] * 1000
    }

    /// 使用同一时钟绘制计时器、倒计时和伤害统计，收起主窗口时仍可观察。
    pub fn draw_results(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        result: Analysis,
        elapsed: u64,
    ) -> Result<()> {
        let left = if self.expanded {
            14 + 612 - 185
        } else {
            scene.screen_view().left + scene.screen_view().width - 195
        };
        let top = if self.expanded { 271 } else { 53 };
        if self.mode == 0 && !self.analysis {
            return Ok(());
        }
        let first = ControlId(scene.document().controls.len());
        let height = if self.analysis { 121 } else { 36 };
        let rect = [left, top, 185, height];
        layout::panel(scene, assets, "training:stats", rect, layout::COMMON, 97)?;
        let time = if self.mode == 2 {
            self.limit_ms().saturating_sub(elapsed)
        } else {
            elapsed
        };
        let clock = format!(
            "{:02}:{:02}.{:01}",
            time / 60000,
            time / 1000 % 60,
            time / 100 % 10
        );
        let mut rows = vec![(
            if self.mode == 2 {
                "定时器"
            } else {
                "计时器"
            },
            clock,
        )];
        if self.analysis {
            rows.extend([
                ("总伤害", result.damage.to_string()),
                ("最高伤害", result.peak.to_string()),
                ("命中次数", result.hits.to_string()),
                ("暴击次数", result.critical.to_string()),
                (
                    "每秒伤害",
                    (result.damage.saturating_mul(1000) / elapsed.max(1000)).to_string(),
                ),
            ]);
        }
        for (i, (label, text)) in rows.into_iter().enumerate() {
            let y = top + 11 + 17 * i as i32;
            layout::text(
                scene,
                assets,
                font,
                &format!("training:stat-{i}"),
                label,
                [left + 13, y, 75, 15],
                IVORY,
            )?;
            let width = font.width(&text)?;
            layout::text(
                scene,
                assets,
                font,
                &format!("training:stat-value-{i}"),
                &text,
                [left + 171 - width, y, width + 1, 15],
                GOLD,
            )?;
        }
        scene.register_fixed_panel(first, 0, rect)
    }
}
