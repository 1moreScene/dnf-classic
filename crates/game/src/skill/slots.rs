//! 原技能管理器的槽号、默认键位及参考服 ParseInitialSkills 的目录分配。
use super::{SkillDataTables, SkillType, input::SkillInputCollection};
use crate::input::KeyboardState;
use anyhow::{Context, Result};
use dnf_protocol::skill::{QUICK_SLOTS, SKILL_SLOT_COUNT, SkillInfo, movable_slot};
use std::borrow::Borrow;

/// 44F4EB..44F593 设置项 20..31。下排 ASDFGH，按项目要求将上排改为 QWERTY。
pub const SHORTCUT_KEYS: [i32; 12] = [55, 73, 58, 60, 61, 62, 71, 77, 59, 72, 74, 79];

/// 98C0CC 只校验鼠标放入的面板页。A4606A 放入快捷栏时直接调用 56AF40，
/// 56AB70 将原技能换回源格，只有进入快捷栏的技能才需要双向检查主动类型。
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
    for (id, slot, direct) in [(source, to, true), (target, from, source.is_none())] {
        let Some(id) = id else { continue };
        let Some(table) = lookup(id) else {
            return false;
        };
        let data = table.borrow();
        if id >= 200 {
            return false;
        }
        if QUICK_SLOTS.contains(&slot) {
            if data.skill_type != SkillType::Active {
                return false;
            }
        } else if direct
            && (slot - 6) / 42 != data.skill_class.unwrap_or(if id >= 170 { 4 } else { 0 })
        {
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
        && let Some(slot) = (0..6).find(|&slot| !occupied[slot])
    {
        return Ok(slot as u8);
    }
    allocate_panel_slot(id, data, occupied)
}

/// ParseInitialSkills 的面板区间。只有等级而无槽号的通知不能替换玩家绑定。
pub fn allocate_panel_slot(
    id: u8,
    data: &SkillDataTables,
    occupied: &[bool; SKILL_SLOT_COUNT],
) -> Result<u8> {
    let class = data.skill_class.unwrap_or(if id >= 170 { 4 } else { 0 });
    let first = 6 + usize::from(class) * 42;
    (first..(first + 42).min(204))
        .find(|&slot| !occupied[slot])
        .map(|slot| slot as u8)
        .context("no free skill panel slot")
}

impl SkillInputCollection {
    /// 同一组技能实例只重排引用，保留空位和 216..221 的真实下标。
    pub fn install_slots(&mut self, info: &SkillInfo) -> Result<()> {
        info.validate()?;
        self.entries.clear();
        self.entries.resize(SKILL_SLOT_COUNT, None);
        for &[slot, id, _] in &info.skills {
            self.entries[usize::from(slot)] = Some(i32::from(id));
        }
        Ok(())
    }

    /// 56A810 两排共享首个新按下标志。按键快照由公共设备在帧末一次性提交。
    pub fn update_shortcuts(&mut self, keyboard: &KeyboardState, enabled: bool) {
        self.sample_shortcuts(keyboard, enabled, &SHORTCUT_KEYS);
    }

    /// 按本角色当前的两排物理键查询，离屏默认输入也走相同仲裁。
    pub fn sample_shortcuts(&mut self, keyboard: &KeyboardState, enabled: bool, keys: &[i32; 12]) {
        self.shortcuts_pressed.fill(false);
        self.extended_shortcuts_pressed.fill(false);
        if enabled && let Some(i) = keys.iter().position(|&key| keyboard.down_once(key)) {
            if i < 6 {
                self.shortcuts_pressed[i] = true;
            } else {
                self.extended_shortcuts_pressed[i - 6] = true;
            }
        }
    }
}
