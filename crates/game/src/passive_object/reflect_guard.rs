//! 5FCD60 鬼印珠。粒子寿命、攻击重置和实际命中计数分别计时。
use crate::global::animation::IsEnd;
use super::*;

pub(super) struct Bead {
    hits: u16,
    limit: u16,
    data: [u8; 4],
    ending: bool,
}

/// 5FCF45 的创建者是角色，子对象不复用珠子的网络标识。
pub(crate) struct Explosion {
    pub position: [i32; 3],
    pub right: bool,
    pub data: [u8; 4],
}

impl PassiveObject {
    /// 5EBDE0、5FCFC0 将构造参数写到百分比加成。五个 WORD 分别控制命中间隔、主体大小、命中上限和爆炸。
    pub(crate) fn reflect_guard_bead(
        &mut self,
        [interval, scale, limit, bonus, size]: [i32; 5],
        now: i32,
    ) -> Result<()> {
        ensure!(
            matches!(self.definition.class, factory::Class::ReflectGuardBead(_))
                && self.bead.is_none(),
            "invalid reflect guard bead"
        );
        let [a, b] = u16::try_from(size)?.to_le_bytes();
        let [c, d] = i16::try_from(bonus)?.to_le_bytes();
        ensure!(
            interval > 0 && scale > 0 && limit > 0 && size > 0,
            "invalid reflect guard data"
        );
        self.attack
            .as_mut()
            .context("missing reflect guard attack")?
            .damage_bonus = self.level;
        self.scale_motion(f32::from(u16::try_from(scale)?) * 0.001)?;
        self.additional.start_interval(interval);
        self.additional.reset_due(now);
        self.bead = Some(Box::new(Bead {
            hits: 0,
            limit: limit.try_into()?,
            data: [a, b, c, d],
            ending: false,
        }));
        Ok(())
    }

    /// 5FD230 仅在活动目标且没有 STUCK 时收到公共命中回调。使用接触框前三个分量，不加半宽。
    pub(super) fn bead_contact(
        &mut self,
        contact: crate::collision::CollisionBox,
        now: i32,
    ) -> Result<()> {
        let factory::Class::ReflectGuardBead(clips) = &self.definition.class else {
            return Ok(());
        };
        let Some(bead) = &mut self.bead else {
            return Ok(());
        };
        let mut effect = clips[1].CreatePooledObject(
            now,
            contact
                .origin
                .map(|n| crate::numeric::truncate_i32(n.into())),
            self.motion.right,
        )?;
        effect.independent = true;
        self.contact_effects.push(effect);
        bead.hits = bead.hits.wrapping_add(1);
        Ok(())
    }

    /// 5FCE20 先完成普通移动。在最后 300 毫秒更换主体；在同一帧达到次数仍会爆炸。
    pub(super) fn advance_bead(&mut self, now: i32, pending: &mut Vec<Explosion>) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        let Some(bead) = self.bead.as_ref() else {
            return Ok(());
        };
        if bead.ending {
            if self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                return self.destroy();
            }
        } else {
            let capped = bead.hits >= bead.limit;
            let data = bead.data;
            let life = self
                .particle
                .as_ref()
                .and_then(|p| p.life)
                .context("missing bead lifetime")?;
            if capped {
                self.bead.as_mut().unwrap().ending = true;
                self.destroy()?;
                if !self.remote {
                    pending.push(Explosion {
                        position: self.position(),
                        right: self.motion.right,
                        data,
                    });
                }
                return Ok(());
            }
            if self.motion.elapsed_ms(now) >= life - 300 {
                let factory::Class::ReflectGuardBead(clips) = &self.definition.class else {
                    unreachable!()
                };
                self.bead.as_mut().unwrap().ending = true;
                let scale = self.body_scale();
                self.install_motion(clips[0].path.to_owned(), Some(clips[0].clip.clone()), now)?;
                self.scale_motion(scale)?;
                self.attack_enabled = false;
            }
        }
        if self.additional.reset_due(now) {
            self.history.reset_for_attack();
        }
        Ok(())
    }

    /// 5FD110 自身被提前销毁且从未切换到消失动作时，原位置再创建独立收尾动画。
    pub(super) fn remove_bead(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        if self.bead.take().is_some_and(|b| !b.ending)
            && let factory::Class::ReflectGuardBead(clips) = &self.definition.class
        {
            let mut end = clips[0].CreatePooledObject(now, self.position(), self.motion.right)?;
            end.independent = true;
            effects.push(end);
        }
        Ok(())
    }
}

#[cfg(test)]
include!("reflect_guard_test.rs");
