//! 67657F → 707670 在已死亡目标上挂接 9 [0,0,1]。归属由本次 13 和同一弹体的 14 确认。
//! 709B20 恢复时只有受体控制席发布 4 或 5。角色和怪物之间不保存相互的强引用。
use crate::character::damage::FallKind;
use crate::global::animation::IsEnd;
use crate::global::object::IsBoss;
mod display;
use super::*;
use crate::jobs::gunner::ranger_awakening::Targets;
use std::sync::Weak;

#[derive(Default)]
pub(super) struct DesperadoContact {
    // 同一目标可在远端 14 到达前连续被两枚 13 命中，也可能由两位枪神交替攻击。
    shots: Vec<([u16; 2], Weak<Targets>)>,
    held: bool,
    all_bosses_dead: bool,
}

impl Monster {
    /// 13 和 14 可以分批送达。弹体可能在 14 到达前已经收到 17，故在 13 留下当次施放的弱引用。
    pub(super) fn note_desperado(&mut self, caster: Weak<Targets>, bullet: [u16; 2]) {
        if self.hp > 0 && !self.acknowledged {
            let contact = self.desperado.get_or_insert_with(Default::default);
            if !contact.all_bosses_dead && !contact.shots.iter().any(|(id, _)| *id == bullet) {
                contact.shots.push((bullet, caster));
            }
        }
    }

    /// 70768E 验证这次施放仍然存活。707702 撤销待死亡动作，707755→+2A0 安装拘束。
    pub(super) fn hold_desperado(&mut self, bullet: [u16; 2], now: i32) -> Result<bool> {
        if self.hp != 0 || self.acknowledged || self.eye_dying() {
            return Ok(false);
        }
        let Some(contact) = self.desperado.as_ref() else {
            return Ok(false);
        };
        if contact.all_bosses_dead {
            return Ok(false);
        }
        let Some((_, cast)) = contact.shots.iter().find(|(id, _)| *id == bullet) else {
            return Ok(false);
        };
        if contact.held {
            return Ok(true);
        }
        let Some(caster) = cast.upgrade() else {
            return Ok(false);
        };
        self.switch(State::Held, now)?;
        if self.state != State::Held {
            return Ok(false);
        }
        let c = self.desperado.as_mut().unwrap();
        c.shots.retain(|(id, _)| *id == bullet);
        c.held = true;
        caster.record(self.identity(), self.position(), self.hit_height());
        Ok(true)
    }

    /// 14 已确认身份。直接进入拘束，避免先触发死亡 ACT 再撤销。非致命回执只删除本枚弹体。
    pub(super) fn confirm_desperado(
        &mut self,
        bullet: [u16; 2],
        hp: i32,
        now: i32,
    ) -> Result<bool> {
        let Some(c) = self.desperado.as_mut() else {
            return Ok(false);
        };
        if c.held {
            return Ok(hp == 0);
        }
        if hp > 0 {
            c.shots.retain(|(id, _)| *id != bullet);
            return Ok(false);
        }
        if hp != 0 || !c.shots.iter().any(|(id, _)| *id == bullet) {
            return Ok(false);
        }
        let previous = self.hp;
        self.hp = 0;
        if self.hold_desperado(bullet, now)? {
            self.sync.pending_death = None;
            return Ok(true);
        }
        self.hp = previous;
        Ok(false)
    }

    /// +29C、+2EC、+2F4 关闭状态切换及攻受击，保持已死亡和击杀归属，开门仍须等释放。
    pub(super) fn held_by_desperado(&self) -> bool {
        self.desperado.as_ref().is_some_and(|c| c.held) && self.hp == 0
    }

    /// 703C21、709CC3 的 4A6A60 仅对尚未释放的状态九生效，使用受体当前时间，不改变碰撞原点。
    pub fn object_draw_offset(&self) -> [i32; 2] {
        if self.state == State::Held
            && self.held_by_desperado()
            && let Some(cast) = self
                .desperado
                .as_ref()
                .and_then(|c| c.shots.first()?.1.upgrade())
        {
            return cast.offset(self.last.unwrap_or(self.created).wrapping_sub(self.created));
        }
        [0; 2]
    }

    /// 503E40…503EDF。CNAIMonster 的 +38 查模板编号，非空末动作先于领主和倒地资源决定状态五。
    fn desperado_air_death(&self) -> bool {
        (self.info.monster_index == 0 || !self.data.has_last_action)
            && IsBoss(self.info.monster_type)
            && self.data.down.is_some()
            && !self.dummy_boss
    }

    /// 43514D 先执行清场，435156 再写场景标志。只通知保留目标的本次觉醒，不影响当前施放动作。
    pub(super) fn boss_checked_desperado(&mut self) {
        if self.acknowledged || (self.desperado.is_none() && self.hp == 0) {
            return;
        }
        let c = self.desperado.get_or_insert_with(Default::default);
        c.all_bosses_dead = true;
        if c.held {
            if let Some(cast) = c.shots.first().and_then(|(_, w)| w.upgrade()) {
                cast.boss_checked();
            }
        } else {
            c.shots.clear();
        }
    }

    /// 709B9B…709DE0 只有控制席选择释放动作。
    pub(super) fn update_desperado(&mut self, controller: bool, now: i32) -> Result<()> {
        let Some(c) = self.desperado.as_mut() else {
            return Ok(());
        };
        if !c.held {
            if c.all_bosses_dead {
                return Ok(());
            }
            c.shots.retain(|(_, cast)| cast.strong_count() != 0);
            if c.shots.is_empty() {
                self.desperado = None;
            }
            return Ok(());
        }
        if self.hp > 0 || self.acknowledged {
            self.desperado = None;
            if self.hp == 0 {
                self.switch(State::Down, now)?;
            }
            return Ok(());
        }
        if !controller
            || self.state != State::Held
            || (!c.all_bosses_dead && c.shots.iter().any(|(_, cast)| cast.strong_count() != 0))
        {
            return Ok(());
        }
        if self.desperado_air_death() {
            self.enter_reaction(State::Damage, FallKind::Distance.impact(300, 100), now)?;
        } else {
            self.end_desperado(now, 2)?;
        }
        Ok(())
    }

    /// 4CCBCB 本体已死，状态四的恢复动作完成时进入状态五，不能起身后回待机。
    pub(super) fn land_desperado(&mut self, now: i32) -> Result<()> {
        if self.damage_phase() == Some(crate::character::state::DamagePhase::Recovery)
            && IsEnd(&self.animation)
        {
            return self.end_desperado(now, 1);
        }
        self.finish_reaction(now)?;
        Ok(())
    }

    /// 709D95 的立即死亡参数为 2。只有收到状态或控制席执行释放时才开启死亡计时。
    fn end_desperado(&mut self, now: i32, action: i32) -> Result<()> {
        self.desperado = None;
        self.switch(State::Down, now)?;
        if let Some(death) = &mut self.death {
            death.action = action;
        }
        Ok(())
    }

    /// 05 先于 14 时保留已验证的 13 归属，等待 14 提交实际 HP。重复到达不得重置目标动作。
    pub(super) fn receive_desperado(
        &mut self,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<Option<bool>> {
        if state == 9 && args == [0, 0, 1] {
            let Some(c) = &self.desperado else {
                return Ok(Some(false));
            };
            if self.acknowledged {
                return Ok(Some(false));
            }
            if self.held_by_desperado() {
                return Ok(Some(self.state == State::Held));
            }
            // 只有一条待定 13 时 05、0C 足以关联。多条未回执则留给 14 的完整弹体身份决定。
            if self.hp == 0
                && let [(bullet, _)] = c.shots.as_slice()
            {
                return self.hold_desperado(*bullet, now).map(Some);
            }
            return Ok(Some(
                c.shots.iter().any(|(_, cast)| cast.strong_count() != 0),
            ));
        }
        if !self.held_by_desperado() {
            return Ok(None);
        }
        match (state, args) {
            (4, [4, 0, 0, 300, 100]) if self.state == State::Held && self.desperado_air_death() => {
                self.enter_reaction(State::Damage, args.to_vec(), now)?;
            }
            (4, _) if self.state == State::Damage && args.len() == 5 => {
                if self.reaction.arguments != args {
                    self.enter_reaction(State::Damage, args.to_vec(), now)?;
                }
            }
            (5, [action @ 1..=2]) => self.end_desperado(now, *action)?,
            _ => return Ok(Some(false)),
        }
        Ok(Some(true))
    }
}
