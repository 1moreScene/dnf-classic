//! NPC 的任务菜单、任务文本和提交。内容与服务端共用同一个 QST 索引。
use crate::global::window::{SetEnableControl, SetVisibleControl};
use super::{GameUi, WindowKind};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::quest::Request;
use dnf_pvf::quest::{Grade, Objective, Quest, QuestCharacter, RewardType};
use std::{collections::BTreeMap, sync::Arc};
mod guide;
mod handbook;
pub(super) mod overhead;
pub(crate) const TRACK_LIMIT: usize = 3;
// 555825 检查的已接任务上限，也是 989800 创建的行数。
pub(crate) const ACTIVE_LIMIT: usize = 10;
mod repeat;
mod reward;
mod video;
#[cfg(test)]
mod audit;

/// 5536F0 根据玩家与任务的等级差选取所有任务列表共用的名称颜色。
pub(super) fn quest_name_color(level: u8, q: &Quest) -> [u8; 4] {
    match level.saturating_sub(q.levels[0]) {
        0..=2 => 0xff3232ffu32.to_le_bytes(),
        3..=6 => 0xff03d5ffu32.to_le_bytes(),
        7..=11 => 0xff02b53eu32.to_le_bytes(),
        _ => [170, 170, 170, 255],
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct QuestWindow {
    pub(crate) tracked: Vec<u16>,
    pub(crate) tracking_changed: bool,
    pub(crate) notice: Option<i32>,
    pub(crate) in_dungeon: bool,
    pub(super) faces: BTreeMap<u32, Option<(String, i32)>>,
    pub(super) episodes: Arc<Vec<dnf_pvf::quest::Episode>>,
    pub(crate) confirm_giveup: Option<u16>,
    pub(crate) manual_request: Option<Request>,
    pub(crate) pvp_grade: u8,
    creature: Option<(i32, u8)>,
    pub(super) table: Arc<BTreeMap<u16, Quest>>,
    pub(crate) owner: Option<u32>,
    selected: Option<u16>,
    choice: Option<u16>,
    repeat: Option<repeat::Repeat>,
    reward: Option<(u16, dnf_protocol::quest::Reward)>,
    closed_reward: Option<u16>,
    hunt_names: BTreeMap<(u8, u32), String>,
    start: usize,
    list_start: usize,
    pub(super) dialog: Option<QuestDialog>,
    pub(super) video: Option<video::ClassChangeVideo>,
    pub(crate) active: BTreeMap<u16, u32>,
    pub(crate) order: Vec<u16>,
    offers: BTreeMap<u32, Vec<u16>>,
    incomplete_bits: std::collections::BTreeSet<u16>,
    previous_offers: std::collections::BTreeSet<u16>,
    new_offers: std::collections::BTreeSet<u16>,
    checked_progress: BTreeMap<u16, bool>,
    pub(crate) progress_dirty: bool,
    pub(crate) visits: Vec<Request>,
    pending: bool,
}
impl QuestWindow {
    /// 5532F0 按在途目标剩余量匹配销毁的物件，同帧按行去掉超过需求的事件。正式进度等命令 35 结果。
    pub(crate) fn building_requests(
        &mut self,
        assets: &Assets,
        dungeon: u16,
        difficulty: u8,
        objects: &[u32],
    ) -> Result<Vec<Request>> {
        let mut requests = Vec::new();
        if self.active.is_empty() {
            return Ok(requests);
        }
        if self.table.is_empty() {
            self.table = Arc::new(Quest::catalog(&assets.pvf)?)
        }
        for (&id, &progress) in &self.active {
            let Some(q) = self.table.get(&id) else {
                continue;
            };
            let mut remaining = progress;
            for &object in objects {
                for bit in q
                    .objective
                    .building_triggers(remaining, dungeon, difficulty, object)
                {
                    requests.push(Request::Building(id, bit));
                    remaining = q
                        .objective
                        .building_progress(remaining, dungeon, difficulty, bit);
                }
            }
        }
        Ok(requests)
    }
    /// 554736..554765 普通地图清场发送 35，护送另需 553C10 确认目标存活。
    pub(crate) fn map_requests(
        &mut self,
        assets: &Assets,
        (map, living): (u32, Vec<u32>),
    ) -> Result<Vec<Request>> {
        if self.active.is_empty() {
            return Ok(Vec::new());
        }
        if self.table.is_empty() {
            self.table = Arc::new(Quest::catalog(&assets.pvf)?);
        }
        Ok(self
            .active
            .iter()
            .filter_map(|(&id, &remaining)| {
                (remaining != 0
                    && matches!(self.table.get(&id)?.objective,
              Objective::ClearMap { map: target, escort } if target == map && escort.is_none_or(|id|living.iter().filter(|&&a|a==id).count()==1)))
                .then_some(Request::Trigger(id, true))
            })
            .collect())
    }

    /// 与频道共用目标计算，只有选角已接和新领取的任务参与死亡与通关更新。
    pub(crate) fn advance(
        &mut self,
        assets: &Assets,
        event: dnf_pvf::quest::QuestEvent,
    ) -> Result<Vec<Request>> {
        let mut requests = Vec::new();
        if self.active.is_empty() {
            return Ok(requests);
        }
        if self.table.is_empty() {
            self.table = Arc::new(Quest::catalog(&assets.pvf)?);
        }
        for (id, progress) in &mut self.active {
            if let Some(q) = self.table.get(id) {
                let next = event.advance(&q.objective, *progress);
                if next != *progress && q.objective.client_metric() {
                    requests.push(Request::Trigger(*id, true));
                } else {
                    *progress = next;
                }
            }
        }
        Ok(requests)
    }
}
/// 107 号窗保存进入时的任务、交付方向和奖励页标记，与详情页的滚动位置分离。
#[derive(Clone, Copy, Debug)]
pub(super) struct QuestDialog {
    id: u16,
    finish: bool,
    choice: Option<u16>,
    pub(super) reward: bool,
}

/// 4835E0 在金币图标右上角以普通数字组绘制数量。委托窗和对白的外框位置不同。
fn gold_reward(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    [x, y]: [i32; 2],
    gold: u32,
) -> Result<()> {
    layout::image(
        scene,
        assets,
        &format!("{key}:gold"),
        "interface/clearreward.img",
        10,
        [x, y],
    )?;
    reward_count(scene, assets, key, [x, y], gold)
}

/// 483600..483637 的数量绘制用于金币和固定物品奖励。
fn reward_count(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    [x, y]: [i32; 2],
    gold: u32,
) -> Result<()> {
    if gold > 1 {
        let spec = super::item_info::IconDecoration::count_spec(gold, None)?;
        scene.add_control(
            dnf_pvf::ui::Control::new(
                format!("{key}:count"),
                [x + 27, y + 1],
                dnf_pvf::ui::Parameters::NumberSet(spec),
            )?,
            assets,
        )?;
    }
    Ok(())
}

/// 98680D 的详情栏步长为 35，A0F299 的对白栏步长为 38。两者都使用物品表图标。
fn draw_rewards(
    scene: &mut Scene,
    assets: &mut Assets,
    prefix: &str,
    dialog: bool,
    [x, y]: [i32; 2],
    items: &[[u32; 2]],
) -> Result<()> {
    for (index, &[item, count]) in items.iter().enumerate() {
        let key = if index == 0 {
            prefix.to_owned()
        } else {
            format!("{prefix}:{index}")
        };
        let left = x + i32::try_from(index)? * if dialog { 38 } else { 35 };
        let (path, frame, d) = if dialog {
            ("interface/questwindow.img", 26, 3)
        } else {
            (layout::COMMON, 57, 1)
        };
        let owner = layout::image(
            scene,
            assets,
            &format!("{key}:slot"),
            path,
            frame,
            [left - d, y - d],
        )?;
        if item == 0 {
            gold_reward(scene, assets, &key, [left, y], count)?
        } else {
            super::item_inventory::item_icon(
                scene,
                assets,
                &format!("{key}:item"),
                item,
                [left, y],
            )?;
            reward_count(scene, assets, &key, [left, y], count)?;
        }
        // 987A82、987B89 和 A1057C..A106C2 的详情、对白两行共用 42 号物品说明。
        reward_preview(scene, assets, owner, [left, y], index.try_into()?, [item, count], dialog)?;
    }
    Ok(())
}

/// 985F00 货币用本地词条，其他奖励打开 42。预览没有背包写入和拖放路由。
fn reward_preview(
    scene: &mut Scene,
    assets: &Assets,
    owner: crate::scene::ControlId,
    at: [i32; 2],
    slot: u16,
    [id, count]: [u32; 2],
    dialog: bool,
) -> Result<()> {
    use super::item_info;
    use dnf_protocol::inventory::Item;
    let catalog = assets.equipped_catalog()?;
    if id <= 1 {
        // 958C6C 的 +2C 保持零，987AE4 写入 +28 的数量只画在图标上。
        let text = if id == 0 {
            assets.strings.getStr(0x364)?.to_owned()
        } else {
            let fields = catalog.item_info(&assets.pvf, id)?;
            item_info::instance_name(assets, &fields, None, 0)?
        };
        let d = if dialog { 3 } else { 0 };
        return scene.register_help_text(owner, [d, d, 34, 34], [d + 17, d], text);
    }
    let equipment = catalog.0.get(&id);
    let item = Item {
        id,
        slot,
        additional: if equipment.is_some() { 0 } else { count },
        durability: equipment.and_then(|e| e.max_durability).unwrap_or_default().try_into()?,
        ..Default::default()
    };
    scene.quest_item_slot(owner, at, &item, dialog);
    Ok(())
}

impl GameUi {
    /// 987D77..987FDD、A0F94A..A0FC11。转职使用目标，觉醒使用当前职业和成长。
    fn career_frame(&self, q: &Quest) -> Result<Option<i32>> {
        let Some(&target) = q.definition.reward_data.first() else {
            return Ok(None);
        };
        let c = self.data.current.as_ref().context("missing quest actor")?;
        let job = i32::from(c.job);
        let grow = i32::from(c.growth & 15);
        Ok(Some(match q.definition.reward_type {
            RewardType::GrowType if job == 5 => target + 7,
            RewardType::GrowType => job * 4 + target - 1,
            RewardType::AwakeningType => match (job, grow) {
                (3, 4) => 49,
                (4, _) => grow + 41,
                (5, 1) => 48,
                (5, 2..=4) => grow + 43,
                // 410917、987EC8 读取 LOGIN_OK 中继端口和后续 DWORD 后的首字节。本频道下发零。
                _ => match job * 4 + grow + 20 {
                    27 => 38,
                    28 => 39,
                    frame => frame,
                },
            },
            RewardType::ExpertJob => *[41, 50, 51, 52]
                .get(usize::try_from(target - 1)?)
                .context("invalid expert reward")?,
            _ => return Ok(None),
        }))
    }
}

/// 986836..986985 和 A0F424..A0F4D8 的可选物品行。点击只记录下标，确认时频道再校验。
fn choices(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    dialog: bool,
    [x, y]: [i32; 2],
    q: &Quest,
    selected: Option<u16>,
) -> Result<()> {
    let items = &q.definition.choices;
    if items.is_empty() {
        return Ok(());
    }
    let prefix = if dialog {
        "npc-dialog:choice"
    } else {
        "quest:choice"
    };
    let (left, top, step) = if dialog {
        (x + 216, y + 88, 38)
    } else {
        (x + 9, y + 199, 35)
    };
    let label = assets
        .strings
        .getStr(if dialog { 5401 } else { 3107 })?
        .to_owned();
    let rect = if dialog {
        [left + step * i32::try_from(items.len())?, top + 5, 216, 24]
    } else {
        [x + 4, y + 184, 216, 14]
    };
    let control = layout::text(
        scene,
        assets,
        font,
        &format!("{prefix}:label"),
        &label,
        rect,
        if dialog {
            super::npc_dialog::COLOR
        } else {
            0xff8dc5ddu32.to_le_bytes()
        },
    )?;
    if dialog {
        scene.set_text_layout(control, crate::scene::TextLayout::DialogTitle)?;
    }
    draw_rewards(scene, assets, prefix, dialog, [left, top], items)?;
    for i in 0..items.len() {
        let at = left + step * i32::try_from(i)?;
        // 98639E 从槽框开始命中，A0F400 对白选择区单独从图标位置开始。
        let inset = i32::from(!dialog);
        let rect = [at - inset, top - inset, 34, 34];
        // 9868AA 和 A0FE52 分别使用 Base 175 和 ItemSelect 0 作悬停光。
        let (path, frame, delta) = if dialog {
            ("interface/itemselect.img", 0, -3)
        } else {
            ("interface/base.img", 175, 1)
        };
        let hit = super::window::hover_hit(
            scene, assets, font, &format!("{prefix}:pick:{i}"), rect, path, frame,
        )?;
        scene.set_position(hit, [at + delta, top + delta])?;
    }
    if let Some(i) = selected.filter(|&i| usize::from(i) < items.len()) {
        let at = left + step * i32::from(i);
        super::item_inventory::selection_mark(scene, assets, prefix, [at, top], dialog)?;
    }
    Ok(())
}

impl GameUi {
    /// 失效控件不能替当前任务指定选项，未选择时禁止提交带可选奖励的任务。
    pub(super) fn choose_reward(&mut self, id: u16, name: &str, dialog: bool) -> bool {
        let Some(index) = name
            .strip_prefix(if dialog {
                "npc-dialog:choice:pick:"
            } else {
                "quest:choice:pick:"
            })
            .and_then(|v| v.parse::<u16>().ok())
        else {
            return false;
        };
        if self
            .quest
            .table
            .get(&id)
            .is_some_and(|q| usize::from(index) < q.definition.choices.len())
        {
            // A10456 和 986A79 分别写入对白 +168 与详情 +104，取消对白不改动底层选择。
            if dialog {
                if let Some(talk) = self.quest.dialog.as_mut().filter(|t| t.id == id && t.reward) {
                    talk.choice = Some(index);
                }
            } else {
                self.quest.choice = Some(index);
            }
        }
        true
    }
    /// 552A20 的选择编号以零开始，无可选项时发送零。
    fn finish_order(&mut self, id: u16, selected: Option<u16>) -> Option<Request> {
        let q = self.quest.table.get(&id)?;
        let choice = if q.definition.choices.is_empty() {
            0
        } else if let Some(index) = selected.filter(|&i| usize::from(i) < q.definition.choices.len()) {
            index
        } else {
            // 9875F2、A123D0 在交付前要求先选择物品。
            self.quest.notice = Some(4120);
            return None;
        };
        Some(Request::Finish(id, choice, 1))
    }
    /// 频道结算与奖励预览共用角色等级、完成记录和金币取整。
    fn quest_rewards(&self, q: &Quest) -> Result<Vec<[u32; 2]>> {
        let mut items = q.items(&self.completed_quests);
        let level = self
            .data
            .current
            .as_ref()
            .context("missing quest actor")?
            .level;
        let (_, gold) = q.basic_reward(level, &items)?;
        for row in &mut items {
            if row[0] == 0 {
                row[1] = gold;
            }
        }
        items.retain(|r| r[1] != 0);
        Ok(items)
    }
    /// 按选角身份与当前 USERINFO 还原接取条件。
    pub(super) fn quest_eligible(&self, q: &Quest) -> bool {
        self.quest_eligible_at(q, None)
    }
    /// 预览下一章时只改变等级，职业和已完成任务等条件仍以本人数据判断。
    fn quest_eligible_at(&self, q: &Quest, level: Option<u8>) -> bool {
        let Some(c) = &self.data.current else {
            return false;
        };
        // 55BA60 缺映射时无法由选角位图区分未完成与已完成。只对受影响的任务
        // 使用同等级的通知 21，预览未到达的等级仍走 QST 条件。
        if level.is_none()
            && self.quest.incomplete_bits.contains(&q.id)
            && self.data.acceptable_quest_level == Some(c.level)
        {
            return self.data.acceptable_quests.contains(&q.id)
                && !self.quest.active.contains_key(&q.id)
                && !q.definition.collision.iter().any(|k| self.quest.active.contains_key(k));
        }
        let actor = QuestCharacter {
            level: level.unwrap_or(c.level),
            job: c.job,
            growth: c.growth,
            expert: c.expert_job,
            pvp_grade: self.quest.pvp_grade,
            creature: self.quest.creature,
        };
        q.available(actor, &self.completed_quests, |id| {
            self.quest.active.contains_key(&id)
        })
    }
    /// 按发放者、交付者以及选角恢复的进度展示，失效任务保留放弃入口。
    pub(super) fn quest_rows(&self, npc: u32) -> Vec<&Quest> {
        self.npc_quests(npc, self.options.current.game.show_all_quests()).collect()
    }

    /// A711A9 先检查委托表是否为空。9815E6 只在列表绘制阶段应用等级差过滤。
    fn npc_quests(&self, npc: u32, all: bool) -> impl Iterator<Item = &Quest> {
        self.quest.table.values().filter(move |q| {
            let Some(c) = self.data.current.as_ref() else {
                return false;
            };
            if self.quest.active.contains_key(&q.id) {
                q.npc == npc || q.complete == npc
            } else {
                q.npc == npc
                    && (all
                        || q.definition.grade == Some(Grade::Epic)
                        || q.definition.event == Some(true)
                        || c.level <= q.levels[0].saturating_add(10))
                    && self.quest_eligible(q)
            }
        })
    }

    /// 只剩低等级任务时仍需保留打开列表及勾选全部的入口。
    pub(super) fn has_npc_quests(&self, npc: u32) -> bool {
        self.npc_quests(npc, true).next().is_some()
    }

    /// 玩家首次点开 NPC 时解析任务索引，窗口重绘不再读取 PVF。
    pub(super) fn has_quests(&mut self, assets: &Assets, npc: u32) -> Result<bool> {
        if self.quest.table.is_empty() {
            self.quest.table = Arc::new(Quest::catalog(&assets.pvf)?);
        }
        self.refresh_quest_creature(assets)?;
        Ok(self.has_npc_quests(npc))
    }

    /// 只有拜访目标、没有店铺或普通台词的 NPC 也要能触发命令 35。
    pub(super) fn has_visit(&self, npc: u32) -> bool {
        self.quest.active.iter().any(|(id, remaining)| {
            *remaining != 0 && self.quest.table.get(id)
                .is_some_and(|q| matches!(q.objective, Objective::Meet(target) if target == npc))
        })
    }

    /// 本人 USERINFO 更新后按新装备与等级重算任务资格，包括在同一 NPC 处连续进化。
    pub(crate) fn refresh_quest_creature(&mut self, assets: &Assets) -> Result<()> {
        self.quest.creature = if let Some(details) = self.data.local_details()
            && let Some(item) = details.equipment.iter().find(|e| e.slot == 19)
        {
            assets
                .equipped_catalog()?
                .item_info(&assets.pvf, item.id)?
                .number("[creature species]")
                .map(|kind| (kind, details.creature_level))
        } else {
            None
        };
        Ok(())
    }
    /// A71190 调用 553610 遍历进行中任务。先向频道报告拜访，交付人可以是另一位 NPC。
    pub(super) fn visit_quest_npc(&mut self, npc: u32) {
        for &id in &self.quest.order {
            let Some(&remaining) = self.quest.active.get(&id) else { continue };
            if remaining != 0
                && self
                    .quest
                    .table
                    .get(&id)
                    .is_some_and(|q| matches!(q.objective,Objective::Meet(target) if target==npc))
            {
                self.quest.visits.push(Request::Trigger(id, true));
            }
        }
    }

    /// 416BCB → 554D80 → 4A28E0。剩余量归零且仍选中交付人时用对白替换菜单。
    pub(crate) fn quest_progress_reply(
        &mut self, assets: &Assets, id: u16, ready: bool, now: u64, allow_dialog: bool,
    ) -> Result<()> {
        let Some(value) = self.quest.active.get_mut(&id) else { return Ok(()) };
        *value = u32::from(!ready);
        self.quest.checked_progress.remove(&id);
        if ready && allow_dialog && !self.quest.in_dungeon && self.npc_dialog.is_none()
            && let Some(npc) = self.selected_npc()
            && self.quest.table.get(&id).is_some_and(|q| q.complete == npc && self.quest_ready(q))
        {
            self.open_npc_quest_detail(assets, npc, id, now)?;
        }
        Ok(())
    }

    /// 只关闭当前详情与目录，不丢失已经领取的任务。
    pub(super) fn close_quests(&mut self) {
        self.quest.repeat = None;
        self.quest.confirm_giveup = None;
        self.quest.owner = None;
        self.quest.dialog = None;
        self.quest.video = None;
        self.quest.list_start = 0;
        self.quest.start = 0;
        self.quest.selected = None;
    }

    /// 986100..986206 关闭右侧详情，左侧仍是 NPC 委托时恢复进行中的任务。
    fn close_npc_quest_detail(&mut self, assets: &Assets) -> Result<()> {
        if self.quest.selected.take().is_some() && self.quest.owner.is_some() {
            self.quest.choice = None;
            self.quest.start = 0;
            self.show_active_quests(assets)?;
        }
        Ok(())
    }

    /// 先合上当前委托内容，再退出 NPC 委托列表。
    pub(super) fn escape_quest(&mut self) {
        if !self.quest.pending && self.quest.selected.take().is_none() {
            self.close_quests()
        }
    }

    /// 金币与胜点按币种槽读取。未锁定的背包装备每个实例计一件，品质种子可以为零。
    fn quest_held(&self, id: u32) -> u64 {
        if matches!(id, 0 | 2) {
            return self
                .data
                .inventory
                .currency(id as u16)
                .unwrap_or_default()
                .into();
        }
        let equipment = self.data.inventory.equipment_types.as_ref().is_some_and(|index| index.contains_key(&id));
        self.data
            .inventory
            .spaces
            .get(&0)
            .into_iter()
            .flat_map(|bag| bag.values())
            .filter(|m| {
                m.id == id
                    && !self
                        .data
                        .item_locks
                        .iter()
                        .any(|l| l.space == 0 && l.slot == m.slot && l.state != 0)
            })
            .map(|m| if equipment { 1 } else { u64::from(m.additional) })
            .sum()
    }

    /// 拜访目标与收集条件在显示和提交时各检查一次，最终扣除由频道执行。
    fn can_finish(&self, q: &Quest) -> bool {
        self.quest.owner == Some(q.complete) && self.quest_ready(q)
    }

    /// 任务手册、头顶和 NPC 对话均须等待频道确认，不能仅凭选中 NPC 或持有材料交付。
    pub(super) fn quest_ready(&self, q: &Quest) -> bool {
        self.quest.active.get(&q.id) == Some(&0) && self.quest_conditions(q)
    }

    /// 556590 在触发前核对本地条件。其他类型由对应事件或频道进度决定。
    fn quest_conditions(&self, q: &Quest) -> bool {
        if !q.creature_matches(self.quest.creature) {
            return false;
        }
        match &q.objective {
            Objective::PvpRank(rank) => self.quest.pvp_grade >= *rank,
            Objective::Hunt(_) | Objective::Meet(_)
            | Objective::ClearMap { .. }
            | Objective::ConditionUnderClear { .. } => true,
            Objective::Seeking(rows) => rows
                .iter()
                .all(|&(id, count)| self.quest_held(id) >= u64::from(count)),
        }
    }

    /// 右栏沿用常驻窗口的焦点、拖动、代际检查和任务操作，委托层只放行常驻 14。
    pub(crate) fn npc_quest_events(
        &mut self,
        events: &[UiEvent],
        scene: &Scene,
        assets: &Assets,
    ) -> Result<Option<Request>> {
        if !self.quest.pending && self.manager.find(WindowKind::Resident(14)).is_some() {
            for event in events {
                if super::navigation::Windows::kind(&event.name) == Some(WindowKind::Resident(14)) {
                    self.events(std::slice::from_ref(event), scene, assets)?;
                }
            }
        }
        self.quest_events(events, assets, scene.elapsed_ms)
    }

    /// 986E2A..986E90 的关闭、接受、放弃、完成互斥，等待回包期间禁止重复提交。
    pub(crate) fn quest_events(
        &mut self,
        events: &[UiEvent],
        assets: &Assets,
        now: u64,
    ) -> Result<Option<Request>> {
        let Some(owner) = self.quest.owner else {
            return Ok(None);
        };
        if self.quest.pending || self.npc_dialog.is_some() {
            return Ok(None);
        }
        if self.quest.repeat.is_some() {
            return self.repeat_events(events);
        }
        for e in events {
            match (&*e.name, &e.kind) {
                ("quest:list-scroll", EventKind::ValueChanged(n)) => {
                    self.quest.list_start = *n as usize
                }
                ("quest:all", EventKind::Checked(all)) => {
                    // 981B0F、981B24 写入账号配置 26。同步草稿，避免之后保存设置时覆盖本次选择。
                    self.options.current.game.set_show_all_quests(*all);
                    self.options.draft.game.set_show_all_quests(*all);
                    self.quest.list_start = 0;
                    self.quest.selected = None;
                }
                ("quest:detail:close" | "quest:back", EventKind::Clicked) => {
                    self.close_npc_quest_detail(assets)?;
                    return Ok(None);
                }
                _ => {}
            }
            if e.name == "quest:scroll"
                && let EventKind::ValueChanged(row) = e.kind
            {
                self.quest.start = row as usize;
            }
        }
        for e in events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Clicked))
        {
            if e.name == "quest:close" {
                self.close_quests();
                return Ok(None);
            }
            if let Some(id) = e
                .name
                .strip_prefix("quest:row:")
                .and_then(|s| s.parse().ok())
            {
                if self.quest_rows(owner).iter().any(|q| q.id == id) {
                    self.select_npc_quest(assets, id, now)?;
                }
                return Ok(None);
            }
            let Some(id) = self.quest.selected else {
                continue;
            };
            if self.choose_reward(id, &e.name, false) {
                return Ok(None);
            }
            let Some(q) = self.quest_rows(owner).into_iter().find(|q| q.id == id) else {
                continue;
            };
            let active = self.quest.active.contains_key(&id);
            let req = match e.name.as_str() {
                "quest:accept" if !active => {
                    // 98751A..987523 不等命令 33 回包。55582A 已满时提示并同样关闭详情。
                    self.close_npc_quest_detail(assets)?;
                    if self.quest.active.len() >= ACTIVE_LIMIT {
                        self.quest.notice = Some(40002);
                        return Ok(None);
                    }
                    Request::Accept(id)
                }
                // 9875A0 与手册共用 54 号确认框，取消时保留 NPC 详情。
                "quest:giveup" if active && self.may_give_up(id) => {
                    self.quest.confirm_giveup = Some(id);
                    return Ok(None);
                }
                "quest:finish" if active && self.can_finish(q) => match self.finish_order(id, self.quest.choice) {
                    Some(req) => req,
                    None => return Ok(None),
                },
                _ => continue,
            };
            if self.repeat_order(req) {
                return Ok(None);
            }
            self.quest.pending = true;
            return Ok(Some(req));
        }
        Ok(None)
    }

    /// 981AC7 点击委托及同一 NPC 的后续任务都以详情替换右侧进行中的任务。
    fn select_npc_quest(&mut self, assets: &Assets, id: u16, now: u64) -> Result<()> {
        self.close_navigation_window(WindowKind::Resident(14))?;
        self.quest.start = 0;
        self.quest.choice = None;
        self.open_quest_dialog(assets, id, now)?;
        self.quest.selected = Some(id);
        Ok(())
    }

    /// 981AA8 → A18947 → A173A0。未领取显示委托，满足交付条件读完成文本，进行中只开详情。
    fn open_quest_dialog(&mut self, assets: &Assets, id: u16, now: u64) -> Result<()> {
        self.prepare_quest_text(assets, id)?;
        self.open_quest_message(assets, id, now, false)
    }

    /// 详情页与对白共用同一份怪物、APC 和被动对象名称缓存。
    pub(super) fn prepare_quest_text(&mut self, assets: &Assets, id: u16) -> Result<()> {
        let q = self.quest.table.get(&id).context("missing quest")?;
        if let Objective::Hunt(rows) = &q.objective {
            use dnf_pvf::town::tutorial::DialogSpeaker::{Apc, Monster};
            for t in rows {
                let key = (t.enemy_type, t.enemy);
                if self.quest.hunt_names.contains_key(&key) {
                    continue;
                }
                if t.enemy_type == 3 {
                    use dnf_pvf::{
                        appearance::numbered_paths, character::TextValue,
                        passive_object::PassiveObjectDocument,
                    };
                    let paths =
                        numbered_paths(&assets.pvf.read("passiveobject/passiveobject.lst")?)?;
                    if let Ok((_, obj)) =
                        PassiveObjectDocument::load_indexed(&assets.pvf, t.enemy, &paths)
                        && let Some(name) = obj.name
                    {
                        let label = if name.starts_with('<') {
                            assets.optional_script_text(&TextValue::reference(&name)?)?
                        } else {
                            Some(name)
                        };
                        if let Some(label) = label {
                            self.quest.hunt_names.insert(key, label);
                        }
                    }
                    continue;
                }
                let enemy = t.enemy.try_into()?;
                let speaker = if t.enemy_type == 1 {
                    Monster(enemy)
                } else {
                    Apc(enemy)
                };
                if let Ok(name) = self.dialog_name(assets, speaker) {
                    self.quest.hunt_names.insert(key, name);
                }
            }
        }
        Ok(())
    }

    /// 973650 与 NPC 发放共用 107 号窗。手册只允许从可接条目进入委托对白。
    pub(super) fn open_quest_message(
        &mut self,
        assets: &Assets,
        id: u16,
        now: u64,
        manual: bool,
    ) -> Result<()> {
        let q = self.quest.table.get(&id).context("missing quest")?;
        let (npc, message) = if !self.quest.active.contains_key(&id) {
            (q.npc, &q.depend)
        } else if (manual && self.manual_can_finish(q)) || (!manual && self.can_finish(q)) {
            (q.complete, &q.solve)
        } else {
            return Ok(());
        };
        let text = assets.script_text(message)?;
        if self.open_dialog_lines(assets, &text, npc, now, None)? {
            self.prepare_class_change_video(assets, id, now);
            self.quest.dialog = Some(QuestDialog {
                id,
                finish: self.quest.active.contains_key(&id),
                choice: None,
                reward: false,
            });
        }
        Ok(())
    }

    /// A122E0、A124F0、A12647 分派任务按钮。过期的条件不允许转为另一种请求。
    pub(crate) fn quest_dialog_events(
        &mut self,
        events: &[UiEvent],
    ) -> Result<(bool, Option<Request>)> {
        if self.quest.repeat.is_some() {
            return Ok((true, self.repeat_events(events)?));
        }
        let Some(talk) = self.quest.dialog.filter(|q| q.reward) else {
            return Ok((false, None));
        };
        for e in events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Clicked))
        {
            if self.choose_reward(talk.id, &e.name, true) {
                return Ok((true, None));
            }
            let req = match e.name.as_str() {
                "npc-dialog:accept" if !talk.finish => Some(Request::Accept(talk.id)),
                "npc-dialog:finish" if talk.finish => match self.finish_order(talk.id, talk.choice) {
                    Some(r) => Some(r),
                    None => return Ok((true, None)),
                },
                "npc-dialog:decline" if !talk.finish => None,
                _ => continue,
            };
            let valid = if let Some(npc) = self.quest.owner {
                self.quest_rows(npc)
                    .iter()
                    .any(|q| q.id == talk.id && (!talk.finish || self.can_finish(q)))
            } else {
                if talk.finish {
                    self.quest
                        .table
                        .get(&talk.id)
                        .is_some_and(|q| self.manual_can_finish(q))
                } else {
                    self.manual_can_accept(talk.id)
                }
            } && self.quest.active.contains_key(&talk.id) == talk.finish
                && !self.quest.pending;
            if valid && req.is_some_and(|r| self.repeat_order(r)) {
                return Ok((true, None));
            }
            self.advance_dialog(true)?;
            if valid && let Some(req) = req {
                self.quest.pending = true;
                return Ok((true, Some(req)));
            }
            return Ok((true, None));
        }
        Ok((false, None))
    }

    /// A10310、A1054A 在普通对白之上合成任务名和奖励页。A18A2D 将任务正文限制为四行。
    pub(super) fn quest_dialog_layer(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        use crate::scene::TextLayout;
        let Some(talk) = self.quest.dialog else {
            return Ok(());
        };
        let q = self
            .quest
            .table
            .get(&talk.id)
            .context("missing displayed quest")?;
        let dialog = self.npc_dialog.as_ref().context("missing dialog window")?;
        let right = dialog.right();
        let offset = assets.dialog_fonts()?.title.width(&dialog.title)?;
        let title = format!("/ {}", assets.script_text(&q.name)?);
        let height = assets.dialog_fonts()?.title.height;
        let subtitle = layout::text(
            scene,
            assets,
            font,
            "npc-dialog:quest",
            &title,
            [
                x + (if right { 26 } else { 186 }) + offset,
                y + 16,
                800,
                height,
            ],
            super::npc_dialog::COLOR,
        )?;
        scene.set_text_layout(subtitle, TextLayout::DialogTitle)?;
        let body = scene.find("npc-dialog:body")?;
        if let dnf_pvf::ui::Parameters::Text(spec) = &mut scene.specs[body.index()] {
            spec.line_limit = 4;
        }
        if !talk.reward {
            return Ok(());
        }
        // 107 已经 begin_modal，只有本页的奖励可以提交悬停说明。
        scene.items.window = Some(self.item_info.clone());
        SetVisibleControl(scene, body, false)?;
        const UI: &str = "interface/npc_dialog_ui.img";
        layout::image(
            scene,
            assets,
            "npc-dialog:divider",
            UI,
            4,
            [x + if right { 147 } else { 166 }, y + 124],
        )?;
        layout::image(scene, assets, "npc-dialog:reward", UI, 3, [x + 176, y + 46])?;
        if let Some(frame) = self.career_frame(q)? {
            layout::image(
                scene,
                assets,
                "npc-dialog:profession",
                "interface/questreward.img",
                frame,
                [x + 230, y + 67],
            )?;
        } else if let items = self.quest_rewards(q)?
            && !items.is_empty()
        {
            let top = if q.definition.choices.is_empty() {
                y + 66
            } else {
                y + 49
            };
            draw_rewards(scene, assets, "npc-dialog", true, [x + 216, top], &items)?;
            let label = assets.strings.getStr(5400)?.to_owned();
            let text = layout::text(
                scene,
                assets,
                font,
                "npc-dialog:label",
                &label,
                [x + 216 + 38 * i32::try_from(items.len())?, top + 5, 320, 24],
                super::npc_dialog::COLOR,
            )?;
            scene.set_text_layout(text, TextLayout::DialogTitle)?;
        }
        choices(scene, assets, font, true, [x, y], q, talk.choice)?;
        let accept = if right { 402 } else { 495 };
        let finish = if right { 456 } else { 549 };
        let left = if talk.finish { finish } else { accept };
        let question = assets
            .strings
            .getStr(if talk.finish { 5403 } else { 5402 })?
            .to_owned();
        let width = assets.dialog_fonts()?.title.width(&question)?;
        let text = layout::text(
            scene,
            assets,
            font,
            "npc-dialog:question",
            &question,
            [x + left - 10 - width, y + 132, width, 24],
            super::npc_dialog::COLOR,
        )?;
        scene.set_text_layout(text, TextLayout::DialogTitle)?;
        if talk.finish {
            layout::numbered_button(
                scene,
                assets,
                font,
                "npc-dialog:finish",
                40006,
                [x + finish, y + 130],
                12,
            )?;
        } else {
            layout::numbered_button(
                scene,
                assets,
                font,
                "npc-dialog:accept",
                40004,
                [x + accept, y + 130],
                12,
            )?;
            layout::numbered_button(
                scene,
                assets,
                font,
                "npc-dialog:decline",
                40005,
                [x + finish, y + 130],
                12,
            )?;
        }
        Ok(())
    }

    /// 只按确认成功的响应改变本地进度及已完成位，不预授予下一阶段。
    pub(crate) fn quest_result(&mut self, req: Request, ok: bool) {
        self.quest.pending = false;
        if !ok {
            return;
        }
        let id = req.id();
        if matches!(req, Request::GiveUp(_) | Request::Finish(..)) {
            let before = self.quest.tracked.len();
            self.quest.tracked.retain(|&v| v != id);
            self.quest.tracking_changed |= before != self.quest.tracked.len();
        }
        match req {
            Request::Accept(_) => {
                if let Some(q) = self.quest.table.get(&id) {
                    self.quest.new_offers.remove(&id);
                    self.quest.previous_offers.remove(&id);
                    self.quest.order.push(id);
                    self.quest.active.insert(id, q.objective.initial_progress());
                }
            }
            Request::GiveUp(_) => {
                self.quest.active.remove(&id);
            }
            Request::Finish(..) => {
                self.quest.active.remove(&id);
                if self
                    .quest
                    .table
                    .get(&id)
                    .is_some_and(|q| q.definition.grade != Some(Grade::NormalyRepeat))
                {
                    self.completed_quests.insert(id);
                }
            }
            Request::Trigger(..) | Request::Building(..) => unreachable!(),
        }
        self.quest.selected = None;
        if !self.quest.active.contains_key(&id) {
            self.quest.order.retain(|&k| k != id);
            self.quest.checked_progress.remove(&id);
        }
        if self
            .quest
            .owner
            .is_some_and(|k| self.quest_rows(k).is_empty())
        {
            self.close_quests()
        }
    }

    /// NPC 对话与导航任务说明共用进行中的收集和击杀进度。
    pub(super) fn quest_condition(
        &self,
        assets: &Assets,
        q: &Quest,
        active: bool,
    ) -> Result<String> {
        // 987205、987264：同一正文只读条件，已接取的收集任务再追加物品进度。
        let mut condition = assets.script_text(&q.condition)?;
        for line in self.quest_progress(assets, q, active)? {
            condition.push('\n');
            condition.push_str(&line);
        }
        Ok(condition)
    }
    /// 556E20 的收集和讨伐目标分别生成一行，供任务提示与说明窗共用。
    fn quest_progress(&self, assets: &Assets, q: &Quest, active: bool) -> Result<Vec<String>> {
        let mut progress = Vec::new();
        if active && let Objective::Seeking(materials) = &q.objective {
            for &(key, count) in materials {
                let fields = assets.equipped_catalog()?.item_info(&assets.pvf, key)?;
                let item = assets.script_text(
                    fields
                        .field("[name]")
                        .and_then(|v| v.text.as_ref())
                        .context("quest item name")?,
                )?;
                let held = self.quest_held(key);
                progress.push(format!("{item} : {held}/{count}"));
            }
        }
        // 556F93、5570B8 在每个目标上独立换算已达成数量。
        if let Some(&remaining) = self.quest.active.get(&q.id)
            && let Objective::Hunt(rows) = &q.objective
        {
            for (i, t) in rows.iter().enumerate() {
                if let Some(name) = self.quest.hunt_names.get(&(t.enemy_type, t.enemy)) {
                    let total = u32::from(t.count);
                    let done = total.saturating_sub((remaining >> (9 * i)) & 0x1ff);
                    progress.push(format!("{name} : {done}/{total}"));
                }
            }
        }
        Ok(progress)
    }

    /// 986E2A、987205 的公共任务详情，NPC 与手册共用任务标记、条件、奖励和按钮位置。
    pub(super) fn draw_quest_detail(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        q: &Quest,
        manual: Option<(&super::IRDWindow, usize)>,
    ) -> Result<()> {
        use super::window;
        const TAG: &str = "interface/quest/quest_tag.img";
        let [x, y] = manual.map_or([334, 153], |(win, _)| win.position);
        let prefix = if manual.is_some() {
            "game-window:quest-info"
        } else {
            "quest:detail"
        };
        let focus = manual.is_none_or(|(w, _)| self.manager.focused(w.handle));
        let active = self.quest.active.contains_key(&q.id);
        let finish = active
            && if manual.is_some() {
                self.manual_can_finish(q)
            } else {
                self.can_finish(q)
            };
        let name = assets.script_text(&q.name)?;
        let frame = window::frame_at(
            scene,
            assets,
            font,
            [x, y],
            true,
            window::FrameStyle {
                name: prefix,
                cells: [19, 20],
                accessory: if manual.is_some() { 11 } else { 0 },
                title: &name,
            },
            focus,
            None,
        )?;
        // 手册及进行中的任务详情将标题居中在主线标记与关闭按钮之间。
        let offset =
            (60 - (228 - font.width(&name)?) / 2).max(if manual.is_some() { 20 } else { 0 });
        scene.set_position(scene.find(&format!("{prefix}:title"))?, [x + offset, y - 7])?;
        layout::image(
            scene,
            assets,
            "quest:paper",
            "interface/quest/reformquestwindow.img",
            7,
            [x - 1, y + 17],
        )?;
        layout::image(
            scene,
            assets,
            "quest:grade",
            TAG,
            q.tag_frame(),
            [x + 19, y - 9],
        )?;
        let condition = self.quest_condition(assets, q, active)?;
        let mut lines = layout::lines(font, &condition, 198)?;
        // 987194..987210 将无 COF 扣减说明放在条件前，采用独立颜色。
        if manual.is_some() {
            lines.insert(0, assets.strings.getStr(40025)?.to_owned());
        }
        // 987D16..987D43 固定奖励单列使用十行正文，987C20 的滚动条高 144。
        let items = self.quest_rewards(q)?;
        let both = !items.is_empty() && !q.definition.choices.is_empty();
        let visible = if both { 6 } else { 10 };
        let max = lines.len().saturating_sub(visible);
        let start = manual.map_or(self.quest.start, |(_, start)| start).min(max);
        if max > 0 || manual.is_some() {
            layout::vertical_scroll(
                scene,
                assets,
                if manual.is_some() {
                    "game-window:quest-info:scroll"
                } else {
                    "quest:scroll"
                },
                [
                    x,
                    y + 19,
                    227,
                    if both {
                        89
                    } else if manual.is_some() {
                        157
                    } else {
                        144
                    },
                ],
                max.try_into()?,
                start,
            )?;
            if max == 0 {
                SetEnableControl(scene, scene.find("game-window:quest-info:scroll")?, false)?;
            }
        }
        for (i, line) in lines.iter().skip(start).take(visible).enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("quest:text:{i}"),
                line,
                [x + 6, y + 24 + i as i32 * 14, 198, 14],
                if manual.is_some() && start + i == 0 {
                    0xffedd568u32.to_le_bytes()
                } else {
                    0xff8dc5ddu32.to_le_bytes()
                },
            )?;
        }
        if let Some(frame) = self.career_frame(q)? {
            layout::image(
                scene,
                assets,
                "quest:reward:profession",
                "interface/questreward.img",
                frame,
                [x + 8, y + 186],
            )?;
        } else if !items.is_empty() {
            let reward_y = if both { y - 55 } else { y };
            // 9866CE、9867C1、483D41：普通奖励单行，物品零使用 ClearReward 第十帧。
            let reward = assets.strings.getStr(40001)?.to_owned();
            layout::text(
                scene,
                assets,
                font,
                "quest:reward",
                &reward,
                [x + 4, reward_y + 184, 216, 14],
                0xff8dc5ddu32.to_le_bytes(),
            )?;
            draw_rewards(
                scene,
                assets,
                "quest:reward",
                false,
                [x + 9, reward_y + 199],
                &items,
            )?;
        }
        choices(scene, assets, font, false, [x, y], q, self.quest.choice)?;
        let (key, id) = if finish {
            ("quest:finish", 40006)
        } else if active {
            ("quest:giveup", 40005)
        } else {
            ("quest:accept", 40004)
        };
        let key = if manual.is_some() {
            if finish {
                "game-window:quest-info:finish"
            } else if active {
                "game-window:quest-info:giveup"
            } else {
                "game-window:quest-info:accept"
            }
        } else {
            key
        };
        let action = layout::numbered_button(scene, assets, font, key, id, [x + 57, y + 238], 12)?;
        SetEnableControl(
            scene,
            action,
            !(self.quest.pending
                || (manual.is_some() && self.quest.in_dungeon)
                || (manual.is_some() && !active && !self.manual_can_accept(q.id))
                || (active && !finish && !self.may_give_up(q.id))))?;
        layout::numbered_button(
            scene,
            assets,
            font,
            if manual.is_some() {
                "game-window:quest-info:back"
            } else {
                "quest:back"
            },
            40003,
            [x + 113, y + 238],
            12,
        )?;

        if let Some((win, _)) = manual {
            frame.finish(scene, win.handle.generation, focus)?;
        }
        Ok(())
    }

    /// 任务标题、描述、条件和完成对话均由原中文词条表解析。
    pub(super) fn draw_quests(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let Some(npc) = self.quest.owner else {
            return Ok(());
        };
        let rows = self.quest_rows(npc);
        scene.begin_modal();
        use super::window;
        let source = dnf_pvf::npc::Npc::load(&assets.pvf, npc)?;
        let name = assets.script_text(source.name.as_ref().context("missing NPC name")?)?;
        let title = window::title(assets, 461, &name)?;
        let [x, y] = [78, 153];
        let selected = rows.iter().find(|q| Some(q.id) == self.quest.selected);
        let active_list = self.manager.find(WindowKind::Resident(14));
        let active_focused = active_list.is_some_and(|handle| self.manager.focused(handle));
        window::frame_at(
            scene,
            assets,
            font,
            [x, y],
            true,
            window::FrameStyle {
                name: "quest",
                cells: [19, 20],
                accessory: 0,
                title: &title,
            },
            selected.is_none() && !active_focused,
            None,
        )?;
        let level = self
            .data
            .current
            .as_ref()
            .context("missing character")?
            .level;
        const TAG: &str = "interface/quest/quest_tag.img";
        let max = rows.len().saturating_sub(9);
        let start = self.quest.list_start.min(max);
        for (i, q) in rows.iter().skip(start).take(9).enumerate() {
            let key = format!("quest:row:{}", q.id);
            let [left, top] = window::list_row(scene, assets, font, &key, [x, y + 18], i)?;
            layout::image(
                scene,
                assets,
                &format!("{key}:grade"),
                TAG,
                q.tag_frame(),
                [left + 3, top + 3],
            )?;
            let label = assets.script_text(&q.name)?;
            let color = quest_name_color(level, q);
            layout::text(
                scene,
                assets,
                font,
                &format!("{key}:name"),
                &label,
                [left + 48, top + 6, 168, 14],
                color,
            )?;
        }
        if max > 0 {
            layout::vertical_scroll(
                scene,
                assets,
                "quest:list-scroll",
                [x, y + 18, 228, 213],
                max.try_into()?,
                start,
            )?;
        }
        let all = assets.strings.getStr(7634)?.to_owned();
        layout::text(
            scene,
            assets,
            font,
            "quest:filter",
            &all,
            [x + 126, y + 243, 86, 14],
            [255; 4],
        )?;
        scene.add_control(
            dnf_pvf::ui::Control::new(
                "quest:all",
                [x + 212, y + 242],
                dnf_pvf::ui::Parameters::BasicCheckBox {
                    checked: self.options.current.game.show_all_quests(),
                },
            )?,
            assets,
        )?;
        if let Some(q) = selected {
            self.draw_quest_detail(scene, assets, font, q, None)?;
        }
        scene.register_window(
            scene.id(scene.modal_start)?,
            npc.into(),
            [x, y, if selected.is_some() { 484 } else { 228 }, 260],
            [0; 4],
            !active_focused,
        )?;
        // 两栏共用模态起点，各自登记命中区和窗口代际。
        if let Some(handle) = active_list {
            self.draw_navigation_window(scene, assets, font, self.manager.window(handle)?)?;
        }
        Ok(())
    }
}

/// 用真实任务表和中文词条构建全部副职业详情、开店、机器管理和公会窗口。
#[test]
fn common_skill_town_panels() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let empty = |a: &mut Assets| {
        Scene::from_document(
            "town",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            a,
        )
    };
    let mut ui = GameUi::default();
    ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
        actor_id: 1,
        job: 0,
        growth: 0,
        level: 60,
        expert_job: 0,
        expert_experience: 0,
    });
    let event = |name: &str, kind| UiEvent {
        control: crate::scene::ControlId(0),
        name: name.into(),
        kind,
        window_generation: None,
    };
    // 核对原始发言者表、名称来源、六职业头像和 -2 帧替代，不依赖后续任务刚好使用特定前缀。
    use dnf_pvf::town::tutorial::{DialogSpeaker::*, DialogWindowImageIndex};
    let faces = DialogWindowImageIndex::parse(&assets.pvf.read("etc/dialogwindowimageindex.etc")?)?;
    for (line, speaker, frame) in [
        ("<npc::1>", Npc(1), 0),
        ("<apc::605>", Apc(605), 0),
        ("<monster::22>", Monster(22), 0),
        ("<npc::-1>", Npc(-1), 43),
        ("<monster::-2>", Monster(-2), 48),
        ("<apc::411>", Apc(411), 48),
    ] {
        assert_eq!(
            DialogWindowImageIndex::speaker_line(line)?,
            Some((speaker, ""))
        );
        let (path, actual) = faces.face(speaker, None)?;
        assert_eq!(actual, frame);
        assets.sprite(path, actual)?;
        assert!(!ui.dialog_name(&assets, speaker)?.is_empty());
    }
    for (job, frame) in [51, 53, 55, 52, 54, 49].into_iter().enumerate() {
        let (path, actual) = faces.face(Npc(0), Some(job.try_into()?))?;
        assert_eq!(actual, frame);
        assets.sprite(path, actual)?;
    }
    // 每段对白分别展开和推进，逐项核对本地化文本。最后一段后仅能进入确认页。
    let replay = |ui: &mut GameUi,
                  assets: &mut Assets,
                  font: &mut Font,
                  id: u16,
                  text: &str,
                  finish: bool|
     -> Result<()> {
        let handle = ui
            .manager
            .find(super::WindowKind::Popup(107))
            .context("missing quest dialog")?;
        for (i, line) in text.lines().filter(|line| !line.is_empty()).enumerate() {
            let state = ui.quest.dialog.context("missing dialog state")?;
            assert!(!state.reward && state.finish == finish);
            assert_eq!(ui.npc_dialog.as_ref().unwrap().message, line);
            ui.key("Enter")?;
            let mut scene = empty(assets)?;
            ui.draw_quests(&mut scene, assets, font)?;
            let window = ui.manager.window(handle)?;
            ui.npc_dialog
                .as_ref()
                .unwrap()
                .build(&mut scene, assets, font, window)?;
            ui.quest_dialog_layer(&mut scene, assets, font, window.position)?;
            ui.update_dialog(&mut scene, font)?;
            let key = if finish {
                "quest:finish"
            } else {
                "quest:accept"
            };
            assert!(scene.find(key)?.index() < scene.modal_start);
            assert!(scene.states[scene.find("npc-dialog:arrow")?.index()].visible);
            let name = match (finish, i) {
                (false, 0) => format!("dialog-{id}"),
                (false, _) => format!("depend-{id}-{i}"),
                (true, _) => format!("complete-{id}-{i}"),
            };
            super::window::snapshot(&mut scene, assets, font, &name)?;
            ui.key("Enter")?;
        }
        assert!(ui.quest.dialog.unwrap().reward && ui.dialog_queue.is_empty());
        Ok(())
    };
    // 真实命中框应高于推进对白的透明按钮，避免点击接受时只退出不发包。
    let press = |scene: &mut Scene, font: &mut Font, action: &str| -> Result<Vec<UiEvent>> {
        let x = if action == "npc-dialog:accept" {
            495
        } else {
            549
        };
        scene.pointer_move(Some([13 + x + 20, 297 + 130 + 8]), font)?;
        assert_eq!(scene.hit(), Some((scene.find(action)?.index(), 0)));
        scene.mouse(true, font)?;
        scene.mouse(false, font)?;
        Ok(scene.drain_events())
    };
    let table = Quest::professions(&assets.pvf)?;
    assert_eq!(table.len(), 8);
    // 任务 38 同时有两个固定项和五个可选项，角色有前置完成位且已经拜访交付人。
    ui.quest.table = Arc::new(Quest::catalog(&assets.pvf)?);
    // 索西雅的 1059。隔离频道应答，检查点击帧、拒绝、重试和成功帧。
    {
        let mut npc = GameUi::default();
        npc.data.current = ui.data.current.clone();
        npc.data.current.as_mut().unwrap().level = 3;
        npc.quest.table = ui.quest.table.clone();
        npc.quest.owner = Some(5);
        let accept = event("quest:accept", EventKind::Clicked);
        for ok in [false, true] {
            npc.quest_events(&[event("quest:row:1059", EventKind::Clicked)], &assets, 0)?;
            if npc.npc_dialog.is_some() {
                npc.key("Escape")?;
            }
            assert!(npc.manager.find(WindowKind::Resident(14)).is_none());
            let mut detail = empty(&mut assets)?;
            npc.draw_quests(&mut detail, &mut assets, &mut font)?;
            let label = if ok { "quest-1059" } else { "quest-1059-denied" };
            super::window::snapshot(&mut detail, &mut assets, &mut font, label)?;
            let button = detail.find("quest:accept")?;
            detail.pointer_move(Some([410, 397]), &mut font)?;
            assert_eq!(detail.hit(), Some((button.index(), 0)));
            detail.mouse(true, &mut font)?;
            detail.mouse(false, &mut font)?;
            let request = npc.quest_events(&detail.drain_events(), &assets, 0)?.unwrap();
            assert!(matches!(request, Request::Accept(1059)));
            assert!(npc.quest.pending && npc.quest.selected.is_none());
            assert!(npc.quest_events(std::slice::from_ref(&accept), &assets, 1)?.is_none());
            let mut pending = empty(&mut assets)?;
            npc.draw_quests(&mut pending, &mut assets, &mut font)?;
            pending.find("quest:row:1059")?;
            pending.find("game-window:active:close")?;
            assert!(pending.find("quest:detail:close").is_err());
            assert!(pending.find("game-window:active:row:1059").is_err());
            super::window::snapshot(&mut pending, &mut assets, &mut font, &format!("{label}-pending"))?;
            npc.quest_result(request, ok);
            npc.load_quest_faces(&assets)?;
            let mut done = empty(&mut assets)?;
            npc.draw_quests(&mut done, &mut assets, &mut font)?;
            done.find("game-window:active:close")?;
            assert!(done.find("quest:detail:close").is_err());
            assert_eq!(done.find("game-window:active:row:1059").is_ok(), ok);
            if ok {
                super::window::snapshot(&mut done, &mut assets, &mut font, "quest-1059-accepted")?;
            }
        }
    }
    // 拆毁 818 的任务在 32 号地下城生效，错误物件、错误地下城和超过剩余量的销毁均不得重复扣减。
    ui.quest.active.insert(4410, 1);
    assert!(
        ui.quest
            .building_requests(&assets, 31, 0, &[818])?
            .is_empty()
    );
    assert!(matches!(
        ui.quest
            .building_requests(&assets, 32, 0, &[815, 818, 818])?
            .as_slice(),
        [Request::Building(4410, 0x10)]
    ));
    assert_eq!(ui.quest.active.remove(&4410), Some(1));
    // 26 必须先在 34 触发，再回到交付人 19。
    ui.quest.owner = Some(19);
    ui.quest.active.insert(26, 1);
    ui.quest.order.push(26);
    ui.visit_quest_npc(19);
    assert!(ui.quest.visits.is_empty() && !ui.can_finish(&ui.quest.table[&26]));
    ui.visit_quest_npc(34);
    assert!(matches!(
        ui.quest.visits.as_slice(),
        [Request::Trigger(26, true)]
    ));
    ui.quest_progress_reply(&assets, 26, true, 0, true)?;
    assert!(ui.can_finish(&ui.quest.table[&26]));
    ui.quest.visits.clear();
    ui.quest.active.remove(&26);
    ui.quest.owner = None;
    // 416EDA 的普通物品格式与资格横幅共用 55，关闭时必须释放模态。
    for (id, items, experience) in [
        (91, vec![[0, 100], [1065, 3], [1001, 3]], 20),
        (2601, vec![], 0),
    ] {
        ui.open_quest_reward(id, dnf_protocol::quest::Reward { experience, items })?;
        let mut scene = empty(&mut assets)?;
        let w = ui
            .manager
            .visible()
            .find(|w| w.kind == super::WindowKind::Popup(55))
            .unwrap();
        ui.draw_quest_reward(&mut scene, &mut assets, &mut font, w)?;
        scene.find(if id == 91 {
            "quest-result:exp"
        } else {
            "quest-result:hell"
        })?;
        super::window::snapshot(
            &mut scene,
            &mut assets,
            &mut font,
            &format!("quest-result-{id}"),
        )?;
        assert!(ui.reward_events(&[event("quest-result:accept", EventKind::Clicked)])?);
        assert!(!ui.reward_events(&[])?);
    }
    ui.completed_quests.insert(37);
    ui.quest.active.insert(38, 0);
    ui.quest.owner = Some(12);
    ui.quest.selected = Some(38);
    let mut detail = empty(&mut assets)?;
    ui.draw_quests(&mut detail, &mut assets, &mut font)?;
    super::window::snapshot(&mut detail, &mut assets, &mut font, "quest-choice")?;
    assert!(ui.finish_order(38, None).is_none());
    assert_eq!(ui.quest.notice.take(), Some(4120));
    let button = detail.find("quest:choice:pick:1")?;
    let [x, y, _, _] = detail.activation_rects[&button.index()];
    let hover = &detail.activation_hover[&button.index()];
    assert_eq!(hover.sprite.path, "interface/base.img");
    assert_eq!((hover.sprite.frame, hover.effect), (175, 2));
    assert_eq!(detail.state(button)?.position, [x + 2, y + 2]);
    assert!(detail.find("quest:choice:selected").is_err());
    detail.pointer_move(Some([x + 5, y + 5]), &mut font)?;
    assert_eq!(detail.hit(), Some((button.index(), 0)));
    detail.mouse(true, &mut font)?;
    detail.mouse(false, &mut font)?;
    ui.quest_events(&detail.drain_events(), &assets, 0)?;
    assert!(matches!(
        ui.finish_order(38, ui.quest.choice),
        Some(Request::Finish(38, 1, 1))
    ));
    let mut chosen = empty(&mut assets)?;
    ui.draw_quests(&mut chosen, &mut assets, &mut font)?;
    for (layer, frame, effect) in [("selected-light", 0, 2), ("selected", 1, 0)] {
        let id = chosen.find(&format!("quest:choice:{layer}"))?;
        let dnf_pvf::ui::Parameters::Image(image) = chosen.parameters(id)? else {
            anyhow::bail!("missing reward selection layer");
        };
        assert_eq!(image.sprite.path, "interface/itemselect.img");
        assert_eq!((image.sprite.frame, image.effect), (frame, effect));
        assert_eq!(chosen.state(id)?.position, [x - 2, y - 2]);
    }
    super::window::snapshot(&mut chosen, &mut assets, &mut font, "quest-chosen")?;
    // 任务 407 每份需要十个 3183。按两份打开 105，越界增加仍为两份，取消不应发命令。
    ui.quest.owner = Some(18);
    ui.quest.active.insert(407, 0);
    ui.quest.selected = Some(407);
    ui.data.inventory.spaces.entry(0).or_default().insert(
        73,
        dnf_protocol::inventory::Item {
            id: 3183,
            slot: 73,
            additional: 20,
            ..Default::default()
        },
    );
    let finish = event("quest:finish", EventKind::Clicked);
    assert!(
        ui.quest_events(std::slice::from_ref(&finish), &assets, 0)?
            .is_none()
            && ui.repeating()
    );
    let mut repeat = empty(&mut assets)?;
    ui.draw_quests(&mut repeat, &mut assets, &mut font)?;
    ui.draw_repeat(&mut repeat, &mut assets, &mut font)?;
    super::window::snapshot(&mut repeat, &mut assets, &mut font, "quest-repeat")?;
    ui.key("Escape")?;
    assert!(!ui.repeating() && ui.quest.selected == Some(407));
    ui.quest_events(&[finish], &assets, 0)?;
    ui.quest_events(
        &[event("quest-repeat:plus-ten", EventKind::Clicked)],
        &assets,
        0,
    )?;
    assert!(matches!(
        ui.quest_events(&[event("quest-repeat:ok", EventKind::Clicked)], &assets, 0)?,
        Some(Request::Finish(407, 0, 2))
    ));
    ui.data.inventory.spaces.remove(&0);
    // 神秘的晶体 1 从手册交付，没有 NPC 窗口。固定奖励十个、可选七个均不决定交付次数。
    ui.quest.owner = None;
    ui.quest.pending = false;
    ui.quest.active.insert(1228, 0);
    ui.quest.choice = Some(1);
    ui.data.inventory.spaces.entry(0).or_default().insert(
        73,
        dnf_protocol::inventory::Item {
            id: 3015,
            slot: 73,
            additional: 10,
            ..Default::default()
        },
    );
    assert!(ui.manual_action(1228, "finish"));
    assert!(!ui.repeating());
    assert!(matches!(ui.quest.manual_request.take(), Some(Request::Finish(1228, 1, 1))));
    ui.quest.pending = false;
    ui.data.inventory.spaces.get_mut(&0).unwrap().get_mut(&73).unwrap().additional = 20;
    assert!(ui.manual_action(1228, "finish"));
    assert!(ui.repeating() && ui.npc_modal() && ui.npc_dialog.is_none());
    assert!(ui.quest_dialog_events(&[event("quest-repeat:cancel", EventKind::Clicked)])?.1.is_none());
    assert!(!ui.repeating() && ui.quest.choice == Some(1));
    assert!(ui.manual_action(1228, "finish"));
    let mut count = empty(&mut assets)?;
    ui.draw_repeat(&mut count, &mut assets, &mut font)?;
    super::window::snapshot(&mut count, &mut assets, &mut font, "quest-repeat-manual")?;
    let ok = count.find("quest-repeat:ok")?;
    let [x, y] = count.state(ok)?.position;
    count.pointer_move(Some([x + 5, y + 5]), &mut font)?;
    assert_eq!(count.hit(), Some((ok.index(), 0)));
    count.mouse(true, &mut font)?;
    count.mouse(false, &mut font)?;
    let clicks = count.drain_events();
    assert!(matches!(ui.quest_dialog_events(&clicks)?, (true, Some(Request::Finish(1228, 1, 2)))));
    assert!(ui.quest.pending && !ui.repeating() && ui.quest_dialog_events(&clicks)?.1.is_none());
    ui.data.inventory.spaces.remove(&0);
    ui.quest = QuestWindow::default();
    ui.completed_quests.clear();
    // 副职业专项快照只加载待测的八条，避免其他可接任务改变行号。
    ui.quest.table = Arc::new(table);
    let table = ui.quest.table.clone();
    for (&id, q) in table.iter() {
        ui.completed_quests = q
            .definition
            .prerequisites
            .iter()
            .flatten()
            .copied()
            .collect();
        assert!(ui.has_quests(&assets, q.npc)?);
        ui.quest.owner = Some(q.npc);
        let mut scene = empty(&mut assets)?;
        ui.draw_quests(&mut scene, &mut assets, &mut font)?;
        let row = scene.find(&format!("quest:row:{id}"))?;
        let [x, y, _, _] = scene.activation_rects[&row.index()];
        // 命中区域在绘制时生成，首帧与实际输入使用同一份场景。
        super::window::snapshot(&mut scene, &mut assets, &mut font, &format!("list-{id}"))?;
        scene.pointer_move(Some([x + 1, y + 21]), &mut font)?;
        assert_ne!(scene.hit(), Some((row.index(), 0)));
        scene.pointer_move(Some([x + 1, y + 1]), &mut font)?;
        super::window::snapshot(&mut scene, &mut assets, &mut font, &format!("hover-{id}"))?;
        assert_eq!(scene.hit(), Some((row.index(), 0)));
        scene.mouse(true, &mut font)?;
        scene.mouse(false, &mut font)?;
        ui.quest_events(&scene.drain_events(), &assets, 0)?;
        assert!(
            ui.quest_events(&[event("quest:accept", EventKind::Clicked)], &assets, 1)?
                .is_none()
        );
        let handle = ui.manager.find(super::WindowKind::Popup(107)).unwrap();
        let depend = assets.script_text(&q.depend)?;
        replay(&mut ui, &mut assets, &mut font, id, &depend, false)?;
        let mut reward = empty(&mut assets)?;
        ui.draw_quests(&mut reward, &mut assets, &mut font)?;
        let window = ui.manager.window(handle)?;
        ui.npc_dialog
            .as_ref()
            .unwrap()
            .build(&mut reward, &mut assets, &mut font, window)?;
        ui.quest_dialog_layer(&mut reward, &mut assets, &mut font, window.position)?;
        ui.update_dialog(&mut reward, &mut font)?;
        super::window::snapshot(&mut reward, &mut assets, &mut font, &format!("offer-{id}"))?;
        reward.find("npc-dialog:accept")?;
        reward.find("npc-dialog:decline")?;
        assert!(reward.find("npc-dialog:finish").is_err());
        assert!(!reward.states[reward.find("npc-dialog:body")?.index()].visible);
        // 同一任务分别走退出、拒绝和接受，只有接受会进入等待频道回执的状态。
        for action in ["Escape", "npc-dialog:decline", "npc-dialog:accept"] {
            if action == "Escape" {
                ui.key("Escape")?;
            } else {
                ui.open_quest_dialog(&assets, id, 0)?;
                for _ in 0..2 * (ui.dialog_queue.len() + 1) {
                    ui.key("Enter")?;
                }
                let clicks = press(&mut reward, &mut font, action)?;
                let (consumed, req) = ui.quest_dialog_events(&clicks)?;
                assert!(consumed);
                assert!(ui.quest_dialog_events(&clicks)?.1.is_none());
                if action == "npc-dialog:accept" {
                    assert!(matches!(req, Some(Request::Accept(qid)) if qid == id));
                    ui.quest_result(Request::Accept(id), false);
                } else {
                    assert!(req.is_none() && !ui.quest.pending);
                }
            }
        }
        assert!(
            ui.npc_dialog.is_none() && ui.dialog_queue.is_empty() && ui.quest.selected == Some(id)
        );
        let mut scene = empty(&mut assets)?;
        ui.draw_quests(&mut scene, &mut assets, &mut font)?;
        scene.find("quest:accept")?;
        scene.find(if q.profession.is_some() {
            "quest:reward:profession"
        } else {
            "quest:reward:count"
        })?;
        scene.find(&format!("quest:row:{id}"))?;
        super::window::snapshot(&mut scene, &mut assets, &mut font, &format!("quest-{id}"))?;
        ui.escape_quest();
        assert!(ui.quest.owner.is_some() && ui.quest.selected.is_none());
        ui.quest.active.insert(id, 1);
        ui.open_quest_dialog(&assets, id, 0)?;
        assert!(ui.npc_dialog.is_none());
        if let Objective::Seeking(items) = &q.objective {
            let bag = ui.data.inventory.spaces.entry(0).or_default();
            for (index, &(id, additional)) in items.iter().enumerate() {
                let slot = (index + 10).try_into()?;
                bag.insert(
                    slot,
                    dnf_protocol::inventory::Item {
                        id,
                        slot,
                        additional,
                        ..Default::default()
                    },
                );
            }
        }
        {
            ui.quest.owner = Some(q.complete);
            // 旧测试只切换交付人就视作拜访成功，实际须经过命令 35 的成功响应。
            ui.open_quest_dialog(&assets, id, 0)?;
            assert!(ui.npc_dialog.is_none());
            ui.quest_progress_reply(&assets, id, true, 0, true)?;
            ui.open_quest_dialog(&assets, id, 0)?;
            ui.quest.selected = Some(id);
            let solve = assets.script_text(&q.solve)?;
            replay(&mut ui, &mut assets, &mut font, id, &solve, true)?;
            let mut reward = empty(&mut assets)?;
            ui.draw_quests(&mut reward, &mut assets, &mut font)?;
            let handle = ui.manager.find(super::WindowKind::Popup(107)).unwrap();
            let window = ui.manager.window(handle)?;
            ui.npc_dialog
                .as_ref()
                .unwrap()
                .build(&mut reward, &mut assets, &mut font, window)?;
            ui.quest_dialog_layer(&mut reward, &mut assets, &mut font, window.position)?;
            ui.update_dialog(&mut reward, &mut font)?;
            reward.find("npc-dialog:finish")?;
            super::window::snapshot(&mut reward, &mut assets, &mut font, &format!("solve-{id}"))?;
            let clicks = press(&mut reward, &mut font, "npc-dialog:finish")?;
            assert!(
                matches!(ui.quest_dialog_events(&clicks)?.1, Some(Request::Finish(qid,0,1)) if qid==id)
            );
            assert!(ui.quest_dialog_events(&clicks)?.1.is_none());
            ui.quest_result(Request::Finish(id, 0, 1), false);
        }
        ui.data.inventory.spaces.remove(&0);
        ui.quest.active.remove(&id);
        ui.close_quests();
    }
    ui.open_guild()?;
    use dnf_protocol::guild::Command;
    let mut modal = None;
    let mut scene = empty(&mut assets)?;
    ui.draw_guild(&mut scene, &mut assets, &mut font)?;
    super::window::snapshot(&mut scene, &mut assets, &mut font, "guild-intro")?;
    assert!(matches!(
        ui.guild_events(
            &[event("guild:yes", EventKind::Clicked)],
            0,
            &mut modal,
            &assets
        ),
        Some(Command::OpenRegistration)
    ));
    ui.guild_result(&assets, &Command::OpenRegistration, None, &mut modal)?;
    let mut scene = empty(&mut assets)?;
    ui.draw_guild(&mut scene, &mut assets, &mut font)?;
    super::window::snapshot(&mut scene, &mut assets, &mut font, "guild-create")?;
    for (i, key, value) in [(0, "name", "公会"), (1, "address", "guild60")] {
        let cmd = ui
            .guild_events(
                &[
                    event(
                        &format!("guild:{key}"),
                        EventKind::TextChanged(value.into()),
                    ),
                    event(&format!("guild:check-{key}"), EventKind::Clicked),
                ],
                100,
                &mut modal,
                &assets,
            )
            .context("missing duplicate check")?;
        assert!(matches!(
            (i, &cmd),
            (0, Command::CheckName(_)) | (1, Command::CheckAddress(_))
        ));
        ui.guild_result(&assets, &cmd, None, &mut modal)?;
    }
    assert!(
        ui.guild_events(
            &[
                event("guild:name", EventKind::TextChanged("公会二".into())),
                event("guild:create", EventKind::Clicked)
            ],
            110,
            &mut modal,
            &assets
        )
        .is_none()
    );
    assert!(
        ui.guild_events(
            &[event("guild:check-name", EventKind::Clicked)],
            3100,
            &mut modal,
            &assets
        )
        .is_none()
    );
    let cmd = ui
        .guild_events(
            &[event("guild:check-name", EventKind::Clicked)],
            3101,
            &mut modal,
            &assets,
        )
        .context("check timeout")?;
    ui.guild_result(&assets, &cmd, None, &mut modal)?;
    assert!(matches!(
        ui.guild_events(
            &[event("guild:create", EventKind::Clicked)],
            3200,
            &mut modal,
            &assets
        ),
        Some(Command::SubmitRegistration)
    ));
    ui.guild_result(&assets, &Command::SubmitRegistration, None, &mut modal)?;
    ui.data.guild = Some(dnf_protocol::guild::GuildInfo {
        name: "公会".into(),
        master: true,
        members: 10,
        experience: 675,
        ..Default::default()
    });
    let mut body = vec![1];
    body.extend(42u32.to_le_bytes());
    dnf_protocol::put_string(&mut body, b"guild60");
    body.extend(0u32.to_le_bytes());
    body.extend(10u16.to_le_bytes());
    body.push(10);
    for i in 0..10 {
        dnf_protocol::put_string(&mut body, format!("Member{i}").as_bytes());
        dnf_protocol::put_string(&mut body, b"");
        body.extend(60u16.to_le_bytes());
        body.extend([
            0,
            0,
            if i == 0 { 255 } else { 1 },
            0,
            0,
            if i == 1 { 2 } else { 3 },
        ]);
        body.extend(0u32.to_le_bytes());
    }
    ui.guild_page(true, &body)?;
    let mut scene = empty(&mut assets)?;
    ui.draw_guild(&mut scene, &mut assets, &mut font)?;
    assert!(scene.find("guild:select:0").is_err());
    let member = scene.find("guild:select:1")?;
    let [x, y, _, _] = scene.activation_rects[&member.index()];
    let idle = super::window::snapshot(&mut scene, &mut assets, &mut font, "guild-members")?;
    scene.pointer_move(Some([x + 5, y + 5]), &mut font)?;
    let hover = super::window::snapshot(&mut scene, &mut assets, &mut font, "guild-hover")?;
    assert_ne!(idle, hover);
    assert_eq!(scene.hit(), Some((member.index(), 0)));
    scene.mouse(true, &mut font)?;
    scene.mouse(false, &mut font)?;
    let events = scene.drain_events();
    ui.guild_input(&mut scene, &events, &mut modal, &assets);
    let mut menu = empty(&mut assets)?;
    ui.draw_guild(&mut menu, &mut assets, &mut font)?;
    super::window::snapshot(&mut menu, &mut assets, &mut font, "guild-menu")?;
    for (i, name) in [
        "guild:menu",
        "guild:kick",
        "guild:delegate",
        "guild:grade:0",
        "guild:grade:4",
        "guild:grade:3",
    ]
    .iter()
    .enumerate()
    {
        let control = menu.find(name)?;
        assert_eq!(
            menu.states[control.index()].position,
            [x + 5, y + 5 + 21 * i as i32]
        );
    }
    assert_eq!(layout::command_rect([638, 478], 5), [548, 354, 100, 126]);
    assert!(menu.find("guild:select:1")?.index() < menu.modal_start);
    ui.guild_events(
        &[event("guild:delegate", EventKind::Clicked)],
        4001,
        &mut modal,
        &assets,
    );
    let mut question = empty(&mut assets)?;
    ui.draw_guild(&mut question, &mut assets, &mut font)?;
    question.find("guild:yes")?;
    assert!(question.find("guild:select:1").is_err());
    ui.escape_guild();
    assert!(ui.guild_window.open);
    ui.guild_events(
        &[event("guild:offline", EventKind::Checked(true))],
        4002,
        &mut modal,
        &assets,
    );
    let mut scene = empty(&mut assets)?;
    ui.draw_guild(&mut scene, &mut assets, &mut font)?;
    assert!(scene.find("guild:select:0").is_err());
    ui.guild_events(
        &[event("guild:scroll", EventKind::ValueChanged(2))],
        4002,
        &mut modal,
        &assets,
    );
    for (n, column) in [(2, "job"), (3, "memo")] {
        ui.guild_events(
            &[event("guild:next", EventKind::Clicked)],
            4003,
            &mut modal,
            &assets,
        );
        let mut scene = empty(&mut assets)?;
        ui.draw_guild(&mut scene, &mut assets, &mut font)?;
        scene.find(&format!("guild:select:0:{column}"))?;
        super::window::snapshot(
            &mut scene,
            &mut assets,
            &mut font,
            &format!("guild-page-{n}"),
        )?;
    }
    ui.close_npc()?;
    ui.data.current.as_mut().unwrap().expert_job = 3;
    ui.data.expert_machine = Some([1, 299]);
    ui.toggle_store(1)?;
    let mut scene = empty(&mut assets)?;
    ui.draw_store(&mut scene, &mut assets, &mut font)?;
    super::window::snapshot(&mut scene, &mut assets, &mut font, "shop")?;
    assert_eq!(scene.focus, Some(scene.find("disjoint:title")?));
    assert!(ui.cycle_store(&mut scene)?);
    assert_eq!(scene.focus, Some(scene.find("disjoint:fee")?));
    assert!(ui.cycle_store(&mut scene)?);
    assert_eq!(scene.focus, Some(scene.find("disjoint:title")?));
    for op in [
        dnf_protocol::production::REPAIR_DISJOINT_MACHINE,
        dnf_protocol::production::UPGRADE_DISJOINT_MACHINE,
        dnf_protocol::production::GIVEUP_EXPERT_JOB,
    ] {
        ui.open_manage(&assets, op)?;
        let mut scene = empty(&mut assets)?;
        ui.draw_store(&mut scene, &mut assets, &mut font)?;
        scene.find("disjoint:ok")?;
    }
    Ok(())
}
