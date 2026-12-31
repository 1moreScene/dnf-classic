//! CNAIMonster 的 [is on the object]。场景内按吊灯实例身份关联，不依赖 MAP 行号。
use crate::global::animation::ProcAnimation;
use crate::global::motion::IsMovablePosCollisionObject;
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Support {
    Seeking,
    Attached(u32),
    Falling { cut: Option<u32>, since: i32 },
}

impl Battle {
    /// 7ACAE8 → 7AC7A0 在物件建立后扫描一次。7ADBF5 由控制席比较灯的实际受击数。
    pub fn sync_chandeliers(&mut self, world: &mut ObjectWorld, now: i32) -> Result<()> {
        // 6248E0 初始化、624840 后加入、6244E0 切换共用 +47C / +1D8 过滤。
        // 房间贡献单独保存，反复同步不叠加，也不改共享的 MOB 模板或其他回避来源。
        let switches = world.switch_chandeliers();
        for m in &mut self.monsters {
            m.chandelier_switches = switches;
            if m.team() <= 11 || m.info.monster_index == 1100 {
                m.chandelier_switches.resistance = 0;
            }
            let Some(limit) = m.data.chandelier_hits else {
                continue;
            };
            if matches!(m.chandelier, Some(Support::Seeking)) {
                let [x, y, z] = m.position();
                m.chandelier = None;
                if let Some(lamp) = world.instances.iter_mut().find(|o| {
                    let [lx, ly, lz] = o.position();
                    o.chandelier_hits().is_some() && x.abs_diff(lx) <= 55 && y == ly && z <= lz
                }) {
                    lamp.bind_chandelier();
                    let [lx, ly, lz] = lamp.position();
                    m.set_attack_position([lx, ly + 1, lz + 10]);
                    m.chandelier = Some(Support::Attached(lamp.id));
                }
            }
            if let Some(Support::Attached(id)) = m.chandelier {
                let lamp = world.instances.iter_mut().find(|o| o.id == id && !o.dead);
                if m.hp <= 0 || m.acknowledged {
                    if let Some(o) = lamp {
                        o.cut_chandelier(now);
                    }
                    m.chandelier = None;
                    continue;
                }
                if m.master() == Some(self.roster.local)
                    && m.state != State::Held
                    && lamp
                        .as_ref()
                        .and_then(|o| o.chandelier_hits())
                        .is_none_or(|hits| hits >= limit)
                {
                    m.release_chandelier(now)?;
                }
            }
            if let Some(Support::Falling { cut, .. }) = &mut m.chandelier
                && let Some(id) = cut.take()
                && let Some(lamp) = world.instances.iter_mut().find(|o| o.id == id)
            {
                lamp.cut_chandelier(now);
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 849970 只返回首个状态为一的开关。
    pub(super) fn lit_chandelier_switch(&self) -> Option<[i32; 3]> {
        self.chandelier_switches.lit
    }

    /// 05 到达时可能已经灭灯，仍按当前房间的实际开关位置校验。
    pub(super) fn chandelier_switch(&self) -> Option<[i32; 3]> {
        self.chandelier_switches.first
    }

    /// 7AC8F0 增加类别 24，解除时移除该临时来源。
    pub(super) fn on_chandelier(&self) -> bool {
        matches!(self.chandelier, Some(Support::Attached(_)))
    }

    /// 7AD19C 在 19 号消息内直接切入 4，重力下落不使用普通受击参数。
    pub(super) fn chandelier_falling(&self) -> bool {
        matches!(self.chandelier, Some(Support::Falling { .. })) && self.state == State::Damage
    }

    /// 7AD1B4…7AD21F 释放灯与乘员，恢复重力；控制端和收到 05 的副本共用。
    pub(super) fn release_chandelier(&mut self, now: i32) -> Result<()> {
        let Some(Support::Attached(id)) = self.chandelier else {
            return Ok(());
        };
        self.reaction.clear();
        self.switch(State::Damage, now)?;
        self.chandelier = Some(Support::Falling {
            cut: Some(id),
            since: now,
        });
        self.act_vertical = Some(0.);
        Ok(())
    }

    /// 7ADC9F 着地后退出状态 4，不可通行时经 +BC 按步长三寻找最近落点。
    pub(super) fn advance_chandelier_fall(
        &mut self,
        map: &CNRDMap,
        dt: i32,
        now: i32,
        controller: bool,
    ) -> Result<()> {
        let Some(Support::Falling { since, .. }) = self.chandelier else {
            return Ok(());
        };
        self.advance_act_height(dt.min(now.wrapping_sub(since).max(0)), controller)?;
        let frames = ProcAnimation(&mut self.animation, now)?;
        self.advance_layers(&frames, now)?;
        if self.position[2] <= 0. {
            self.chandelier = None;
            self.act_vertical = None;
            if controller {
                let [x, y, _] = self.position();
                let foot = self.footprint();
                if let Some([x, y]) = crate::global::motion::SimpleMoveToNearMovablePos([x, y], 240, |x, y| {
                    let mut at = foot.clone();
                    at.position = [x, y, 0];
                    IsMovablePosCollisionObject(map, &at, 0, &[])
                }) {
                    self.set_attack_position([x, y, 0]);
                }
            }
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }
}
