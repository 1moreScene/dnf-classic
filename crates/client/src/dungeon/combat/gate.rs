//! 普通地下城 54F0A0 的过门判定。每次更新只消费 54F994 跳转表的一个分支。
use dnf_game::global::object::IsBoss;
use super::{Assets, Direction, MoveMap, RoomCombat, Scene};
use crate::{dungeon::gauge::COMBO, layout::image};
use anyhow::Result;
use dnf_game::dungeon::PathGate;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    #[default]
    Entering,
    Ready,
    Waiting(i32),
    Loot(i32),
    Leaving,
}

pub(super) type Positions = [Option<[i32; 2]>; 4];

#[derive(Default)]
pub(super) struct Passage {
    phase: Phase,
    pub(super) directions: [Option<Direction>; 4],
    last_request: Option<i32>,
}

impl Passage {
    /// 549EF8、54F118 在装图及战斗中阻止出生点直接折返。
    pub(super) fn locked(&self) -> bool {
        self.phase == Phase::Entering
    }

    /// 54F252 按方向统计存活队员。只有严格超过前一最大值才更换目标，角色提示各自独立。
    fn advance<'a>(
        &mut self,
        gates: &'a [PathGate],
        positions: Positions,
        now: i32,
        has_drop: impl FnOnce(&PathGate) -> bool,
    ) -> Option<&'a PathGate> {
        let alive = positions.iter().flatten().count();
        self.directions.fill(None);
        let mut selected = None;
        let mut most = 0;
        for gate in gates.iter().filter(|g| g.destination.is_some()) {
            let mut count = 0;
            for (seat, pos) in positions.iter().enumerate() {
                if pos.is_some_and(|p| gate.contains(p)) {
                    count += 1;
                    if !self.locked() {
                        self.directions[seat] = Some(gate.direction);
                    }
                }
            }
            if count > most {
                most = count;
                selected = Some(gate);
            }
        }
        let majority = most > alive / 2;
        self.phase = match self.phase {
            Phase::Entering if majority => Phase::Entering,
            Phase::Entering => Phase::Ready,
            Phase::Ready | Phase::Waiting(_) if alive != 0 && most == alive => Phase::Loot(now),
            Phase::Ready | Phase::Waiting(_) if !majority => Phase::Ready,
            Phase::Ready => Phase::Waiting(now),
            Phase::Waiting(start) if now.wrapping_sub(start) > 5000 => Phase::Loot(now),
            Phase::Waiting(start) => Phase::Waiting(start),
            // 54F37A、54F678 只在过半时检查所选门，地面实例的件数不延长时钟。
            Phase::Loot(start) => {
                if majority && now.wrapping_sub(start) <= 2000 && selected.is_some_and(has_drop) {
                    Phase::Loot(start)
                } else {
                    Phase::Leaving
                }
            }
            Phase::Leaving => return selected,
        };
        None
    }

    /// 5491A0 仅在状态 2 取整秒，严格到达五秒时仍可画一帧零。
    fn countdown(&self, now: i32) -> Option<i32> {
        let Phase::Waiting(start) = self.phase else {
            return None;
        };
        Some(5 - now.wrapping_sub(start).clamp(0, 5000) / 1000)
    }
}

impl RoomCombat {
    /// 54F6AB、48FE10 由队长提交当帧方向及自己的坐标。队长本人可以在门外。
    pub(super) fn gate_request(
        &mut self,
        gates: &[PathGate],
        positions: Positions,
        local: [i32; 2],
        now: i32,
    ) -> Option<MoveMap> {
        if !self.battle.open()
            || self.cleared
            || self.battle.monsters.iter().any(|m| {
                m.is_map_monster() && m.hostile && IsBoss(m.info.monster_type)
            })
            || self
                .battle
                .apcs
                .iter()
                .any(|a| a.hostile() && IsBoss(a.info.monster_type))
        {
            self.passage = Passage::default();
            return None;
        }
        let leaving = self.passage.phase == Phase::Leaving;
        let gate = self.passage.advance(gates, positions, now, |g| {
            Self::drop_in_gate(&self.ground, g)
        });
        if !leaving
            || self.moving
            || !self.battle.is_host()
            || self
                .passage
                .last_request
                .is_some_and(|t| now.wrapping_sub(t) < 1000)
        {
            return None;
        }
        // 48FE59..48FE69 先重启发送间隔，48FF00 随后才排除方向 4。
        self.passage.last_request = Some(now);
        let position = gate?.destination?.map(|v| v as u8);
        self.moving = true;
        Some(MoveMap {
            position,
            actor_position: local.map(|v| v as u32),
            value_490033: 0,
            values_54: Default::default(),
            values_6c: Default::default(),
            random: rand::random(),
        })
    }

    /// 4E6D99 以各角色自己的对象时钟切换两帧，沿用姓名所在的角色投影和层次。
    pub(in crate::dungeon) fn draw_gate_direction(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        seat: u8,
        [x, y]: [i32; 2],
        elapsed: i32,
    ) -> Result<()> {
        if let Some(Some(direction)) = self.passage.directions.get(usize::from(seat)) {
            let frame = 75 + 2 * *direction as i32 + ((elapsed as u32 / 250) & 1) as i32;
            image(
                scene,
                assets,
                &format!("gate-direction-{seat}"),
                "interface/popup.img",
                frame,
                [x + 10, y - 10],
            )?;
        }
        Ok(())
    }

    /// 离屏回放读取与绘制器相同的时钟。
    pub(in crate::dungeon) fn gate_countdown(&self, now: i32) -> Option<i32> {
        self.passage.countdown(now)
    }

    /// 54EFFE、55014E、BB6AA3 把非负数字映射到基帧 122 之后，坐标不跟随镜头。
    pub(in crate::dungeon) fn draw_gate_countdown(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        now: i32,
    ) -> Result<()> {
        if let Some(seconds) = self.gate_countdown(now) {
            image(
                scene,
                assets,
                "gate-countdown",
                COMBO,
                123 + seconds,
                [285, 220],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "gate_test.rs"]
mod tests;

#[cfg(test)]
include!("gate_support_test.rs");
