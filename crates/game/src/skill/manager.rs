//! 60 版管理器按槽引用角色的技能。角色的检查器持有唯一指令记录，详情与槽位通知分别提交。
use super::{CNRDSkill, CNRDSkillManager, SkillCollection, SkillCommandBindings, slots};
use crate::{command::CNCommandChecker, global::skill::GetSkill};
use anyhow::{Context, Result, ensure};
use dnf_protocol::skill::{QUICK_SLOTS, SKILL_SLOT_COUNT};
use std::collections::BTreeMap;

#[allow(non_snake_case)]
impl CNRDSkillManager {
    /// A179 56AC90，槽号与技能号分别传入。装载者先校验数据来源，管理器不复制实例。
    pub(super) fn setSkill(&mut self, slot: u8, index: i32) -> Result<()> {
        let entry = self
            .entries
            .get_mut(usize::from(slot))
            .context("invalid skill slot")?;
        *entry = Some(index);
        Ok(())
    }

    /// A180 56B360 保留原顺序。APC 的短表和有重复引用的表都只取第一个命中。
    pub fn getSlotNumber(&self, index: i32) -> Option<usize> {
        self.entries.iter().position(|entry| *entry == Some(index))
    }

    /// A181 按技能号查两排，返回 60 版快捷键设置中的序号。槽号由 QUICK_SLOTS 还原。
    /// 56B5F6、56B697 的输入消费者另核对首槽，重复项不能跨过前面的面板绑定。
    pub fn getQuickSlotNumber(&self, index: i32) -> Option<usize> {
        QUICK_SLOTS
            .iter()
            .position(|&slot| self.entries.get(usize::from(slot)) == Some(&Some(index)))
    }

    /// A184 56AB50 先从当前表解析槽号，再按该角色的编号表借用实际实例。
    pub fn getSkill<'a>(&self, slot: usize, skills: &'a SkillCollection) -> Option<&'a CNRDSkill> {
        GetSkill(skills, self.entries.get(slot).copied().flatten()?)
    }

    /// 只在 CHR 初次创建时优先分配普通快捷栏。正式通知按保存的槽号安装。
    pub(crate) fn install_initial(
        &mut self,
        skills: &SkillCollection,
        initial: impl Iterator<Item = i32>,
    ) -> Result<()> {
        let mut occupied = [false; SKILL_SLOT_COUNT];
        self.entries.resize(occupied.len(), None);
        for index in initial {
            let skill = GetSkill(skills, index).context("missing initial skill")?;
            let slot = slots::allocate_slot(index.try_into()?, &skill.data, &occupied)?;
            self.setSkill(slot, index)?;
            occupied[usize::from(slot)] = true;
        }
        Ok(())
    }

    /// 详情没有槽号。先验证学习表、保留仍在用的槽，再按本次通知顺序补分类页。
    fn plan_slots(
        &self,
        skills: &SkillCollection,
        levels: &[[u8; 2]],
        learned: &BTreeMap<i32, i32>,
    ) -> Result<Vec<Option<i32>>> {
        let mut entries = self.entries.clone();
        let mut occupied = [false; SKILL_SLOT_COUNT];
        entries.resize(occupied.len(), None);
        for (entry, used) in entries.iter_mut().zip(&mut occupied) {
            *entry = entry.filter(|id| learned.get(id).is_some_and(|&level| level > 0));
            *used = entry.is_some();
        }
        for &[id, rank] in levels {
            let index = i32::from(id);
            if rank > 0 && !entries.contains(&Some(index)) {
                let skill = GetSkill(skills, index).context("missing learned skill")?;
                let slot = usize::from(slots::allocate_panel_slot(id, &skill.data, &occupied)?);
                occupied[slot] = true;
                entries[slot] = Some(index);
            }
        }
        Ok(entries)
    }

    /// A178、A187 借用同一角色的检查器与技能表。资源解析完成前不改动在用的槽或指令。
    pub(crate) fn install_levels(
        &mut self,
        skills: &mut SkillCollection,
        checker: &mut CNCommandChecker,
        levels: &[[u8; 2]],
        load: impl FnOnce(&[i32], &mut CNCommandChecker) -> Result<BTreeMap<i32, SkillCommandBindings>>,
    ) -> Result<()> {
        let mut learned = BTreeMap::new();
        for &[index, rank] in levels {
            ensure!(
                learned.insert(i32::from(index), i32::from(rank)).is_none(),
                "duplicate learned skill"
            );
        }
        let entries = self.plan_slots(skills, levels, &learned)?;
        let level = |index: &i32| learned.get(index).copied().unwrap_or(0);
        let mut missing = Vec::new();
        for (&index, skill) in &skills.skills {
            let next = level(&index);
            let bindings = if skill.learned_level == 0 && next > 0 {
                let Some(known) = self.inactive_commands.get(&index) else {
                    missing.push(index);
                    continue;
                };
                known
            } else if skill.learned_level > 0 && next == 0 {
                &skill.command_bindings
            } else {
                continue;
            };
            bindings.validate(checker)?;
        }
        if !missing.is_empty() {
            let mut staged = checker.clone();
            let commands = load(&missing, &mut staged)?;
            for index in &missing {
                commands
                    .get(index)
                    .context("skill commands missing")?
                    .validate(&staged)?;
            }
            *checker = staged;
            self.inactive_commands.extend(commands);
        }
        for (&index, skill) in &mut skills.skills {
            let next = level(&index);
            if skill.learned_level > 0 && next == 0 {
                // A185 的注销职责仅用于移出学习表的记录，换位及等级刷新不注销。
                self.inactive_commands
                    .insert(index, skill.detach_commands(checker)?);
                if self.pending_skill == Some(index) {
                    self.pending_skill = None;
                }
            } else if skill.learned_level == 0 && next > 0 {
                let bindings = self
                    .inactive_commands
                    .remove(&index)
                    .context("skill commands missing")?;
                skill.attach_commands(bindings, checker)?;
            }
            skill.set_learned_level(next);
        }
        self.entries = entries;
        Ok(())
    }
}
