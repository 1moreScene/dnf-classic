//! 原技能管理器的槽号、默认键位及参考服 ParseInitialSkills 的目录分配。
use super::{CNRDSkillManager, SkillDataTables, SkillType};
use crate::global::input::IsKey;
use crate::input::KeyboardState;
use anyhow::{Context, Result};
use dnf_protocol::skill::{QUICK_SLOTS, SKILL_SLOT_COUNT, SkillInfo, movable_slot};
use std::borrow::Borrow;

/// 44F4EB..44F593 设置项 20..31。下排 ASDFGH，按项目要求将上排改为 QWERTY。
pub const SHORTCUT_KEYS: [i32; 12] = [55, 73, 58, 60, 61, 62, 71, 77, 59, 72, 74, 79];

/// 98BC20 的普通页从下排快捷格之后开始，204 起为公会保留格。
const PANEL_FIRST: u8 = (QUICK_SLOTS.len() / 2) as u8;
use dnf_protocol::skill::GUILD_SLOT_FIRST as PANEL_END;
const PAGE_SIZE: u8 = 42;

/// 技能页与 ParseInitialSkills 的分类缺省值共用。
pub fn panel_class(id: u8, data: &SkillDataTables) -> u8 {
    data.skill_class.unwrap_or(if i32::from(id) >= crate::jobs::constants::common::CANCEL_BACK_STEP { 4 } else { 0 })
}

/// 98BC20 用每页 42 格定位普通面板，排除两排快捷键和公会保留格。
pub fn panel_page(slot: u8) -> Option<u8> {
    (PANEL_FIRST..PANEL_END)
        .contains(&slot)
        .then(|| (slot - PANEL_FIRST) / PAGE_SIZE)
}

/// A45F27..A45FBB、56B080：跨页替换先将旧技能移回所属页，再将新技能移入空快捷格。
/// 98C1C4 从快捷栏放到窗口空白处时也按该页首个空位处理。
pub fn skill_moves<'a>(
    info: &SkillInfo,
    from: u8,
    to: Option<u8>,
    lookup: impl Fn(u8) -> Option<&'a SkillDataTables>,
) -> Option<Vec<[u8; 2]>> {
    let at = |slot| {
        info.skills
            .iter()
            .find(|row| row[0] == slot)
            .map(|row| row[1])
    };
    let free = |id, data: &SkillDataTables| {
        let mut occupied = [false; SKILL_SLOT_COUNT];
        for &[slot, _, _] in &info.skills {
            *occupied.get_mut(usize::from(slot))? = true;
        }
        allocate_panel_slot(id, data, &occupied).ok()
    };
    let id = at(from)?;
    let source = lookup(id)?;
    let to = match to {
        Some(slot) => slot,
        None if QUICK_SLOTS.contains(&from) => free(id, source)?,
        None => return None,
    };
    if panel_page(from).is_some()
        && QUICK_SLOTS.contains(&to)
        && let Some(old) = at(to)
    {
        let target = lookup(old)?;
        if panel_class(id, source) != panel_class(old, target) {
            let first = [free(old, target)?, to];
            let second = [to, from];
            let mut next = info.clone();
            next.swap(first);
            return (can_move_skill(info, first, &lookup) && can_move_skill(&next, second, lookup))
                .then(|| vec![first, second]);
        }
    }
    (from != to && can_move_skill(info, [from, to], lookup)).then(|| vec![[from, to]])
}

/// 每条命令 30 的两端都须落在允许的槽位，56B080 的两个请求均允许空端在前。
pub fn can_move_skill<T: Borrow<SkillDataTables>>(
    info: &SkillInfo,
    [from, to]: [u8; 2],
    mut lookup: impl FnMut(u8) -> Option<T>,
) -> bool {
    if !movable_slot(from) || !movable_slot(to) {
        return false;
    }
    let at = |slot| {
        info.skills
            .iter()
            .find(|row| row[0] == slot)
            .map(|row| row[1])
    };
    // 频道允许空端在前，单个技能仍需按实际落点校验。
    let (source, target) = (at(from), at(to));
    for (id, slot) in [(source, to), (target, from)] {
        let Some(id) = id else { continue };
        let Some(table) = lookup(id) else {
            return false;
        };
        let data = table.borrow();
        if id >= dnf_protocol::skill::GUILD_SKILL_FIRST {
            return false;
        }
        if QUICK_SLOTS.contains(&slot) {
            if data.skill_type != SkillType::Active {
                return false;
            }
        } else if panel_page(slot) != Some(panel_class(id, data)) {
            return false;
        }
    }
    source.is_some() || target.is_some()
}

/// 按 CHR 顺序为尚未分配的技能找空位。扩展栏只接受显式移动。
pub fn allocate_slot(
    id: u8,
    data: &SkillDataTables,
    occupied: &[bool; SKILL_SLOT_COUNT],
) -> Result<u8> {
    if data.skill_type == SkillType::Active
        && let Some(slot) = QUICK_SLOTS[..usize::from(PANEL_FIRST)]
            .iter()
            .copied()
            .find(|&slot| !occupied[usize::from(slot)])
    {
        return Ok(slot);
    }
    allocate_panel_slot(id, data, occupied)
}

/// ParseInitialSkills 的面板区间。只有等级而无槽号的通知不能替换玩家绑定。
pub fn allocate_panel_slot(
    id: u8,
    data: &SkillDataTables,
    occupied: &[bool; SKILL_SLOT_COUNT],
) -> Result<u8> {
    CNRDSkillManager::getEmptySlot(panel_class(id, data), occupied)
        .context("no free skill panel slot")
}

impl CNRDSkillManager {
    /// A182 A45F63 只核实按分类查空位。末页截到保留格之前，不继续搜索其它页。
    #[allow(non_snake_case)]
    fn getEmptySlot(class: u8, occupied: &[bool; SKILL_SLOT_COUNT]) -> Option<u8> {
        let first = usize::from(PANEL_FIRST) + usize::from(class) * usize::from(PAGE_SIZE);
        (first..(first + usize::from(PAGE_SIZE)).min(usize::from(PANEL_END)))
            .find(|&slot| !occupied[slot])
            .map(|slot| slot as u8)
    }

    /// 同一组技能实例只重排引用，保留空位和 216..221 的真实下标。
    pub fn install_slots(&mut self, info: &SkillInfo) -> Result<()> {
        info.validate()?;
        self.entries.clear();
        self.entries.resize(SKILL_SLOT_COUNT, None);
        for &[slot, id, _] in &info.skills {
            self.setSkill(slot, i32::from(id))?;
        }
        Ok(())
    }

    /// 56A810 两排共享首个新按下标志。按键快照由公共设备在帧末一次性提交。
    pub fn update_shortcuts(&mut self, keyboard: &KeyboardState, enabled: bool) {
        self.sample_shortcuts(keyboard, enabled, &SHORTCUT_KEYS);
    }

    /// 按本角色当前的两排物理键查询，离屏默认输入也走相同仲裁。
    pub fn sample_shortcuts(&mut self, keyboard: &KeyboardState, enabled: bool, keys: &[i32; 12]) {
        self.sample_devices(keyboard, None, enabled, keys);
    }

    /// 主、次设备先合并同一键的持续状态，再按普通栏到扩展栏的原有顺序选出唯一按下沿。
    pub(crate) fn sample_devices(
        &mut self,
        keyboard: &KeyboardState,
        secondary: Option<&KeyboardState>,
        enabled: bool,
        keys: &[i32; 12],
    ) -> [bool; 12] {
        self.shortcuts_pressed.fill(false);
        self.extended_shortcuts_pressed.fill(false);
        let held = keys.map(|key| {
            enabled && (IsKey(keyboard, key) || secondary.is_some_and(|other| IsKey(other, key)))
        });
        if let Some(i) = held.iter().enumerate().position(|(i, &down)| {
            down && !keyboard.was_down(keys[i])
                && !secondary.is_some_and(|other| other.was_down(keys[i]))
        }) {
            if i < self.shortcuts_pressed.len() {
                self.shortcuts_pressed[i] = true;
            } else {
                self.extended_shortcuts_pressed[i - self.shortcuts_pressed.len()] = true;
            }
        }
        held
    }
}

#[cfg(test)]
#[path = "slots_test.rs"]
mod slots_test;
