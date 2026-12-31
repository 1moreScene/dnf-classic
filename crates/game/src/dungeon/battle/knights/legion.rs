//! 8120A0 将阿克雄的目标双标识交给本房勒格恩，80D7B0 在各自状态 23 入口解析。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;

impl Monster {
    /// 812894 从第 4 帧起逐次遍历，未指定目标时不以本机角色代替。
    pub(in crate::dungeon::battle) fn legion_order(
        &self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> Option<([u16; 2], i32)> {
        if !party.controller
            || self.info.monster_index != 50063
            || self.hp <= 0
            || !matches!(self.state, State::Attack(i) if self.data.skills[i].index == 2)
            || !GetAnimationFrameIndex(&self.animation).is_some_and(|f| f >= 4)
        {
            return None;
        }
        let (id, pos) = self.live_target(player, party, apcs)?;
        Some((id, pos[0]))
    }

    /// 80D7C7 已在命令动作内的士兵不重复清轴或重新播放。
    pub(in crate::dungeon::battle) fn legion_sliding(&self) -> bool {
        self.state == State::Custom(6) && self.info.monster_index == 704
    }

    /// 80D88C 方向 4 保留当前面向，51CC50 找到目标时按严格小于比较 X。
    pub(in crate::dungeon::battle) fn start_legion_slide(
        &mut self,
        target: [u16; 2],
        x: Option<i32>,
        now: i32,
    ) -> Result<bool> {
        if self.info.monster_index != 704
            || self.hp <= 0
            || self.acknowledged
            || self.soldier_sleeping()
            || self.legion_sliding()
            || !self.active()
        {
            return Ok(false);
        }
        if let Some(x) = x {
            self.right = self.position()[0] < x;
        }
        self.knight.as_mut().unwrap().slide_target = Some(target);
        self.switch(State::Custom(6), now)?;
        Ok(true)
    }

    /// 81061F…81066A 仅控制端在帧 1 写一次速度，接收端通过 04 推进相同的轴。
    pub(in crate::dungeon::battle) fn advance_legion(
        &mut self,
        controller: bool,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        if !controller
            || !self.legion_sliding()
            || GetAnimationFrameIndex(&self.animation) != Some(1)
        {
            return Ok(());
        }
        if self.attack_motion.emitted == 0 {
            self.start_horizontal_slide(self.right, 1400, 2000)?;
            self.attack_motion.emitted = 1;
        }
        // 810670 → 4BAB70(2) 在本图取 13。每次帧 1 更新都以当前位置发射，不加普通攻击的偏移。
        let dust = &self.data.knight.as_ref().unwrap().visual.dust;
        player
            .particles
            .emit_at_position(dust, self.position(), !self.right, now);
        Ok(())
    }
}

impl Battle {
    /// 812162 只认登记号 704。由士兵的控制席提交状态包，避免接收端再发命令。
    pub(in crate::dungeon::battle) fn order_legion(
        &mut self,
        target: [u16; 2],
        x: i32,
        now: i32,
    ) -> Result<()> {
        let local = self.local_actor();
        for m in &mut self.monsters {
            if m.master() == Some(local) {
                m.start_legion_slide(target, Some(x), now)?;
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 810414 初始化十秒间隔。81039D 在起身后才调用 80FAF0，每个实例独立续期。
    pub(in crate::dungeon::battle) fn formation_due(&mut self, now: i32) -> bool {
        if self.info.monster_index != 705
            || self.hp <= 0
            || self.acknowledged
            || self.soldier_sleeping()
        {
            return false;
        }
        let k = self.knight.as_mut().unwrap();
        if now.wrapping_sub(k.formation_clock.unwrap_or(self.created)) < 10000 {
            return false;
        }
        k.formation_clock = Some(now);
        true
    }

    /// 80C370、80C4C0 与 80C9F3 共用 80B700。侍剑骑兵的行进模式仍由 509062 停止。
    pub(in crate::dungeon::battle) fn advance_soldier_mode(
        &mut self,
        target: bool,
        now: i32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        if !(id == 701 || native_rtti::expeller(id) || id == 705 && self.has_native_ai_mode()) {
            return Ok(());
        }
        self.advance_native_ai_mode_base(target, now)?;
        self.soldier_pursuit_sound();
        match (self.native_ai_mode.mode, target) {
            (0, _) => self.initialize_native_ai_mode(now)?,
            (22, _) if native_rtti::expeller(id) => self.change_native_ai_mode(13, now)?,
            (13..=15 | 4, true) => self.change_native_ai_mode(5, now)?,
            (4 | 5, false) => self.change_native_ai_mode(13, now)?,
            _ => {}
        }
        Ok(())
    }
}

impl Battle {
    /// 80E860 取最左侧 CNTinSwordManExpeller。80FC68 两个轴都避开各自上次的目的坐标。
    pub(in crate::dungeon::battle) fn order_formation(
        &mut self,
        index: usize,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let eligible =
            |m: &Monster| m.info.monster_index == 705 && m.active() && m.hp > 0 && !m.acknowledged;
        let Some((leader, m)) = self
            .monsters
            .iter()
            .enumerate()
            .filter(|(_, m)| eligible(m))
            .min_by_key(|(_, m)| m.position()[0])
        else {
            return Ok(());
        };
        if leader != index {
            return Ok(());
        }
        let start = m.position()[0] / 48 * 48;
        let end = map.columns() as i32 * 16;
        let floating = m.data.floating_height > 0;
        let local = self.local_actor();
        let mut remaining = self
            .monsters
            .iter()
            .enumerate()
            .filter(|(i, m)| *i != leader && eligible(m) && m.master() == Some(local))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if remaining.is_empty() || start >= end {
            return Ok(());
        }
        self.monsters[leader].change_native_ai_mode(15, now)?;
        for x in (start..end).step_by(48) {
            for y in (0..480).step_by(48) {
                let Some(slot) = remaining.iter().position(|&i| {
                    self.monsters[i]
                        .knight
                        .as_ref()
                        .is_some_and(|k| k.formation_position.is_none_or(|[a, b]| x != a && y != b))
                }) else {
                    continue;
                };
                if !self.monsters[leader]
                    .control
                    .path
                    .destination_open(map, [x, y], floating)
                {
                    continue;
                }
                let m = &mut self.monsters[remaining.remove(slot)];
                m.knight.as_mut().unwrap().formation_position = Some([x, y]);
                m.set_native_ai_destination([x, y], now)?;
                if remaining.is_empty() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
