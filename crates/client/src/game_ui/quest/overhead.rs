//! 4A3110 只选一个任务或服务标志。头顶点击与绘制使用同一个判定。
use super::{GameUi, Grade, Objective, Quest, Request};
use crate::{assets::Assets, layout, scene::Scene, town::NpcTarget};
use anyhow::Result;
use dnf_protocol::town::LEARN_SKILL_TUTORIAL;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::game_ui) enum Mark {
    Complete(u16),
    Change,
    Epic(u16),
    Teacher,
    List,
    Mail,
    MailFull,
    Awaken(u16),
    Evolve(u16),
    Daily(u16),
    Event(u16),
    NewEpic(u16),
    NewCommon,
}

impl Mark {
    /// 4A2664..4A2700 偶数帧为加色层，相邻奇数帧为前景。
    pub(in crate::game_ui) fn frame(self) -> i32 {
        match self {
            Self::Complete(_) => 8,
            Self::Change => 6,
            Self::Epic(_) => 0,
            Self::Teacher => 10,
            Self::List => 2,
            Self::Mail => 12,
            Self::MailFull => 14,
            Self::Awaken(_) => 16,
            Self::Evolve(_) => 18,
            Self::Daily(_) => 26,
            Self::Event(_) => 20,
            Self::NewEpic(_) => 24,
            Self::NewCommon => 22,
        }
    }

    /// 55731A..55734C、554E2A 的 +1B0 使两层同时闪烁，并开启头顶的直接入口。
    pub(in crate::game_ui) fn direct(self) -> Option<u16> {
        match self {
            Self::Complete(id)
            | Self::Epic(id)
            | Self::NewEpic(id)
            | Self::Awaken(id)
            | Self::Evolve(id)
            | Self::Daily(id)
            | Self::Event(id) => Some(id),
            _ => None,
        }
    }
}

/// 4A2826、4A3045 的教学箭头共用底图、加色脉冲与前景三层。
fn arrow(scene: &mut Scene, assets: &mut Assets, key: &str, pos: [i32; 2]) -> Result<()> {
    let path = "interface/tutorial.img";
    layout::image(scene, assets, &format!("{key}:back"), path, 26, pos)?;
    let light = layout::additive_image(scene, assets, &format!("{key}:light"), path, 25, pos)?;
    scene.alpha_cycles.push((light, 500, [100, 255]));
    layout::image(scene, assets, key, path, 24, pos)?;
    Ok(())
}

impl GameUi {
    /// 首次进入按委托人建索引，选角已有的可接任务作为通知 21 的比较基线。
    pub(crate) fn install_quest_offers(&mut self, assets: &Assets) -> Result<()> {
        if self.quest.table.is_empty() {
            self.quest.table = Arc::new(Quest::catalog(&assets.pvf)?);
        }
        self.refresh_quest_creature(assets)?;
        self.quest.checked_progress.clear();
        self.quest.progress_dirty = true;
        self.quest.offers.clear();
        let mapping = dnf_pvf::quest::completion_mapping(&assets.pvf)?;
        self.quest.incomplete_bits.clear();
        for q in self.quest.table.values() {
            self.quest.offers.entry(q.npc).or_default().push(q.id);
            if std::iter::once(&q.id)
                .chain(q.definition.prerequisites.iter().flatten())
                .chain(&q.definition.collision)
                .any(|id| !mapping.contains_key(id))
            {
                self.quest.incomplete_bits.insert(q.id);
            }
        }
        self.quest.previous_offers = self
            .quest
            .table
            .values()
            .filter(|q| !self.quest.active.contains_key(&q.id) && self.quest_eligible(q))
            .map(|q| q.id)
            .collect();
        self.quest.new_offers.clear();
        Ok(())
    }

    /// 428EC3、556110、557470 比较前后两批编号，已在进行中的任务不计新增。
    pub(crate) fn update_quest_offers(&mut self) {
        let current = self
            .data
            .acceptable_quests
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        self.quest.new_offers = current
            .difference(&self.quest.previous_offers)
            .filter(|id| !self.quest.active.contains_key(id))
            .copied()
            .collect();
        self.quest.previous_offers = current;
    }

    /// 复用选角或最近一次通知 21 的候选集，开图移动只遍历可接项，排除新接取的任务。
    pub(in crate::game_ui) fn town_map_offers(&self) -> impl Iterator<Item = (&Quest, bool)> {
        self.quest.previous_offers.iter().filter_map(|id| {
            let q = self.quest.table.get(id)?;
            (!self.quest.active.contains_key(id) && self.quest_eligible(q))
                .then(|| (q, self.quest.new_offers.contains(id)))
        })
    }

    /// 556590、5568A0、5568CF。收集物足够或不足时各报告一次，等待频道更新剩余量。
    pub(crate) fn check_quest_progress(&mut self) -> Option<Request> {
        if !self.quest.progress_dirty {
            return None;
        }
        for (&id, &remaining) in &self.quest.active {
            let Some(q) = self.quest.table.get(&id) else {
                continue;
            };
            if !matches!(q.objective, Objective::Seeking(_) | Objective::PvpRank(_)) {
                continue;
            }
            let ready = self.quest_conditions(q);
            if ready == (remaining == 0) {
                self.quest.checked_progress.remove(&id);
            } else if self.quest.checked_progress.insert(id, ready) != Some(ready) {
                return Some(Request::Trigger(id, ready));
            }
        }
        self.quest.progress_dirty = false;
        None
    }

    /// A79470 在分开头顶和主体之前检查教学，绘制和点击共用已读状态。
    pub(in crate::game_ui) fn npc_tutorial(&self, npc: u32) -> Option<u8> {
        match npc {
            1 if self.completed_modules.contains(&16)
                && !self.completed_modules.contains(&LEARN_SKILL_TUTORIAL) =>
            {
                Some(LEARN_SKILL_TUTORIAL)
            }
            1000 if !self.completed_modules.contains(&51)
                && [105, 2].iter().any(|id| self.quest.active.contains_key(id)) =>
            {
                Some(51)
            }
            _ => None,
        }
    }

    /// 4A3110 先看进行中任务，按选角槽顺序选择，随后才查发放表、职业教学和邮箱。
    pub(in crate::game_ui) fn npc_mark(&self, target: NpcTarget) -> Option<Mark> {
        use Mark::*;
        let npc = target.index?;
        let actor = self.data.current.as_ref()?;
        if self.quest.in_dungeon && npc != 1000 {
            return None;
        }
        let teacher = actor.level >= 3 && actor.job < 7 && target.skills & (1 << actor.job) != 0;
        if teacher && self.npc_tutorial(npc) == Some(LEARN_SKILL_TUTORIAL) {
            return Some(Teacher);
        }
        for &id in &self.quest.order {
            if self.quest.active.get(&id) == Some(&0)
                && self
                    .quest
                    .table
                    .get(&id)
                    .is_some_and(|q| q.complete == npc && self.quest_ready(q))
            {
                return Some(Complete(id));
            }
        }
        let mut special = None;
        let mut daily = None;
        let mut epic = None;
        let mut has_visible = false;
        let mut new_common = false;
        let mut new_epic = false;
        for id in self.quest.offers.get(&npc).into_iter().flatten() {
            let q = &self.quest.table[id];
            if self.quest.active.contains_key(id) || !self.quest_eligible(q) {
                continue;
            }
            has_visible |= self.options.current.game.show_all_quests()
                || actor.level.saturating_sub(q.levels[0]) <= 11;
            let grade = q.definition.grade;
            if self.quest.new_offers.contains(id) {
                new_common |= matches!(grade, Some(Grade::NormalyRepeat | Grade::CommonUnique));
                new_epic |= grade == Some(Grade::Epic);
            }
            // 4A34EB..4A35A8 单独扫描品级，即使转职等标记因等级差隐藏也要保留。
            if grade == Some(Grade::Daily) {
                daily.get_or_insert(*id);
            } else if grade == Some(Grade::Epic) {
                epic.get_or_insert(*id);
            }
            // 4A3390..4A34EB 按类别分别遍历，同类别沿用第一项。
            let (rank, mark) = if q.definition.event == Some(true) {
                (0, Event(*id))
            } else if q.definition.job_change == Some(1) {
                (1, Change)
            } else if q.definition.job_change == Some(2) {
                (2, Awaken(*id))
            } else if q.definition.job_change == Some(10) {
                (3, Evolve(*id))
            } else {
                continue;
            };
            if special.is_none_or(|(best, _)| rank < best) {
                special = Some((rank, mark));
            }
        }
        if has_visible && let Some((_, mark)) = special {
            return Some(mark);
        }
        if let Some(id) = daily {
            return Some(Daily(id));
        }
        if let Some(id) = epic {
            return Some(if new_epic { NewEpic(id) } else { Epic(id) });
        }
        if new_common {
            return Some(NewCommon);
        }
        if has_visible {
            return Some(List);
        }
        if teacher {
            return Some(Teacher);
        }
        if target.post_box {
            let (count, remaining) = self.mail.overhead_counts();
            if count + remaining > 20 {
                return Some(MailFull);
            }
            if count > 0 {
                return Some(Mail);
            }
        }
        None
    }

    /// 4A2E70 以首帧头顶为原点，菜单指示与教学箭头独立于任务标志。
    pub(crate) fn draw_npc_marks(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        for i in 0..scene.town_npcs.len() {
            let target = scene.town_npcs[i];
            let Some(npc) = target.index else { continue };
            let state = scene.state(target.control)?;
            if !state.visible || !state.alive {
                continue;
            }
            let x = state.position[0];
            let top = target.head + 13;
            // A6BC8B..A6BCCD 扫描委托人全部可接任务，史诗、成就和活动覆盖教学指针。
            scene.town_npcs[i].quest_cursor =
                self.quest.offers.get(&npc).into_iter().flatten().any(|id| {
                    let q = &self.quest.table[id];
                    (matches!(q.definition.grade, Some(Grade::Epic | Grade::Achievement))
                        || q.definition.event == Some(true))
                        && !self.quest.active.contains_key(id)
                        && self.quest_eligible(q)
                });
            let key = format!("npc-mark:{npc}:{}", target.control.index());
            if let Some(mark) = self.npc_mark(target) {
                let pos = [x - 30, top - 70];
                let path = "common/etc/npcquest.img";
                let f = mark.frame();
                let [w, h] = assets.sprite(path, f + 1)?.canvas;
                scene.town_npcs[i].mark_rect = Some([pos[0], pos[1], w, h]);
                let light = layout::additive_image(
                    scene,
                    assets,
                    &format!("{key}:light:{f}"),
                    path,
                    f,
                    pos,
                )?;
                let face = layout::image(
                    scene,
                    assets,
                    &format!("{key}:face:{}", f + 1),
                    path,
                    f + 1,
                    pos,
                )?;
                if mark.direct().is_some() || mark == Mark::Change {
                    scene.alpha_cycles.push((light, 400, [255, 0]));
                    scene.alpha_cycles.push((face, 400, [255, 0]));
                } else {
                    scene.alpha_cycles.push((light, 400, [255, 130]));
                }
                if mark == Mark::Change {
                    arrow(scene, assets, &format!("{key}:change"), [x - 10, top - 130])?;
                }
            }
            if self.selected_npc() == Some(npc) {
                let left = scene
                    .local_body
                    .is_some_and(|(body, _)| scene.states[body.index()].position[0] < x);
                let (frame, dx) = if left { (74, -33) } else { (73, 10) };
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:selected"),
                    "interface/popup.img",
                    frame,
                    [x + dx, top - 10],
                )?;
            }
            if self.quest.in_dungeon && self.npc_tutorial(npc) == Some(51) {
                arrow(
                    scene,
                    assets,
                    &format!("{key}:tutorial"),
                    [x - 11, top - 65],
                )?;
            }
        }
        Ok(())
    }
}

/// 在同一个委托人上切换任务分类，核对多条件竞争、教学优先级及邮箱容量边界。
#[cfg(test)]
#[test]
fn mark_priority() -> Result<()> {
    use Mark::*;
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut ui = GameUi::default();
    ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
        actor_id: 1,
        job: 0,
        growth: 0,
        level: 1,
        expert_job: 0,
        expert_experience: 0,
    });
    ui.install_quest_offers(&assets)?;
    let mut target = NpcTarget {
        control: crate::scene::ControlId(0),
        index: Some(2),
        rect: [0; 4],
        head: 0,
        skills: 0,
        post_box: false,
        quest_cursor: false,
        mark_rect: None,
    };
    ui.quest.offers.insert(2, vec![101]);
    assert_eq!(ui.npc_mark(target), Some(Epic(101)));
    ui.quest.new_offers.insert(101);
    assert_eq!(ui.npc_mark(target), Some(NewEpic(101)));
    for (grade, job, event, mark) in [
        (Grade::Daily, None, false, Daily(101)),
        (Grade::Daily, Some(1), false, Change),
        (Grade::Daily, Some(10), false, Evolve(101)),
        (Grade::Epic, Some(1), true, Event(101)),
        (Grade::CommonUnique, None, false, NewCommon),
    ] {
        let q = Arc::get_mut(&mut ui.quest.table)
            .unwrap()
            .get_mut(&101)
            .unwrap();
        q.definition.grade = Some(grade);
        q.definition.job_change = job;
        q.definition.event = Some(event);
        assert_eq!(ui.npc_mark(target), Some(mark));
    }
    ui.quest.new_offers.clear();
    assert_eq!(ui.npc_mark(target), Some(List));
    let q = Arc::get_mut(&mut ui.quest.table)
        .unwrap()
        .get_mut(&101)
        .unwrap();
    q.definition.job_change = Some(2);
    ui.data.current.as_mut().unwrap().growth = 1;
    assert_eq!(ui.npc_mark(target), Some(Awaken(101)));
    ui.quest.offers.clear();
    target.index = Some(1);
    target.skills = 1;
    ui.data.current.as_mut().unwrap().level = 3;
    assert_eq!(ui.npc_mark(target), Some(Teacher));
    ui.quest.order.push(101);
    ui.quest.active.insert(101, 0);
    assert_eq!(ui.npc_mark(target), Some(Complete(101)));
    ui.completed_modules.insert(16);
    assert_eq!(ui.npc_mark(target), Some(Teacher));
    ui.completed_modules.insert(17);
    assert_eq!(ui.npc_mark(target), Some(Complete(101)));
    ui.quest.in_dungeon = true;
    assert_eq!(ui.npc_mark(target), None);
    ui.quest.in_dungeon = false;
    target.index = Some(2);
    target.skills = 0;
    target.post_box = true;
    for (n, mark) in [
        (0i16, None),
        (1, Some(Mail)),
        (20, Some(Mail)),
        (21, Some(MailFull)),
    ] {
        ui.mail_notification(&assets, &n.to_le_bytes())?;
        assert_eq!(ui.npc_mark(target), mark);
    }
    ui.quest.active.insert(105, 1);
    assert_eq!(ui.npc_tutorial(1000), Some(51));
    for module in [17, 51, 64] {
        ui.completed_modules.remove(&module);
        assert!(ui.open_tutorial(&mut assets, i32::from(module), 0)?);
        ui.advance_dialog(true)?;
        assert!(ui.completed_modules.contains(&module));
    }
    assert_eq!(ui.npc_tutorial(1000), None);
    Ok(())
}
