//! 7CC590、7CC69C、7CC704。特殊追击者的攻击次数和恢复时钟与空投的名额无关。
use crate::global::animation::IsEnd;
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData};
use super::*;
use crate::{
    action::Key,
    character::{
        active_status::ActiveStatus, equipment_effects::Restore, recovery::RecoveryVisual,
    },
    passive_object::EffectClip,
    skill::{CNRDSkill, SkillModifierChain},
};

pub(super) enum Extra {
    Heading {
        remaining: i32,
        attack: Box<AttackInfo>,
    },
    Heal {
        hp: bool,
        amount: i32,
        clip: EffectClip,
        casting: bool,
        delivered: bool,
    },
    Basic,
}

impl Extra {
    /// 7CD853 至 7CD8B3 的偏移依次是百分比、状态种类、概率、等级和持续时间。
    pub(super) fn load(
        m: &Monster,
        pvf: &Archive,
        s: &CNRDSkill,
        modifier: &mut SkillModifierChain,
    ) -> Result<Self> {
        Ok(match m.info.monster_index {
            60015 => {
                let mut attack = m
                    .data
                    .skills
                    .iter()
                    .find(|k| k.index == 0)
                    .and_then(|k| k.attack.clone())
                    .context("missing Heading ATK")?;
                SetCurrentAttackBonusRate(
                    &mut attack,
                    GetAttackBonusRate(s, 9, Some(modifier)) - 100,
                );
                let status = &mut attack.active_status[0];
                status.status = ActiveStatus::Stun as i32;
                status.probability = GetLevelData(s, 10, s.level, Some(modifier)) as f32 * 0.1;
                status.level = GetLevelData(s, 11, s.level, Some(modifier));
                status.duration = GetLevelData(s, 12, s.level, Some(modifier));
                Self::Heading {
                    remaining: GetIntData(s, 5, Some(modifier)),
                    attack: Box::new(attack),
                }
            }
            60016 | 60017 => {
                let hp = m.info.monster_index == 60016;
                let amount = GetLevelData(s, if hp { 13 } else { 14 }, s.level, Some(modifier));
                let clip = RecoveryVisual::clip(pvf, hp)?;
                Self::Heal {
                    hp,
                    amount,
                    clip,
                    casting: false,
                    delivered: false,
                }
            }
            _ => Self::Basic,
        })
    }

    /// 7CCC00 只找同队未满的角色，7CCC9D 相同比例保留先遇到的一位。接收方以原目标为准。
    pub(super) fn recover(
        &mut self,
        m: &mut Monster,
        p: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &mut [Apc],
        map: &CNRDMap,
        now: i32,
        dt: i32,
    ) -> Result<bool> {
        let Self::Heal {
            hp,
            amount,
            clip,
            casting,
            delivered,
        } = self
        else {
            return Ok(false);
        };
        if !*casting && party.controller {
            if matches!(m.state, State::Attack(_)) {
                if !IsEnd(&m.animation) {
                    m.advance_robot_jump(map, now, dt)?;
                    return Ok(true);
                }
                if m.control.target.is_some() {
                    m.set_extra(4, now, &mut vec![])?;
                    m.state_changed = true;
                    *casting = true;
                } else {
                    m.switch(State::Waiting, now)?;
                }
            } else {
                let mut best = 1f32;
                let mut target = None;
                for (actor, team) in std::iter::once(&*p)
                    .chain(party.others.iter().copied())
                    .map(|actor| (actor, actor.runtime.combat_team()))
                    .chain(
                        apcs.iter()
                            .filter(|a| !a.acknowledged && !a.unsummoning())
                            .map(|a| (&a.player, a.team)),
                    )
                {
                    let r = &actor.runtime;
                    if r.hp.dead || team != m.team() {
                        continue;
                    }
                    let Some(id) = r.network_identity else {
                        continue;
                    };
                    let (current, maximum) = if *hp {
                        (r.hp.value, r.attributes.integer("[hp max]")?)
                    } else {
                        (actor.usage.mp.value, actor.skill_environment.maximum_mp)
                    };
                    if maximum > 0 && (current as f32) / (maximum as f32) < best {
                        best = (current as f32) / (maximum as f32);
                        target = Some((id, r.position(), r.footprint));
                    }
                }
                m.assign_ai_target(target.map(|(id, _, _)| Key::Character(id)), now, true);
                if let Some((_, to, size)) = target {
                    let slot = m.data.attack_slot(0).context("missing heal action")?;
                    let kind = m.data.attack_kinds.first().context("missing heal range")?;
                    let from = m.position();
                    m.right = to[0] >= from[0];
                    if vehicle::attack_area(
                        kind.ranges,
                        [to[0] - from[0], to[1] - from[1]],
                        size,
                        m.right,
                        m.data.keep_distance.unwrap_or(0),
                    ) {
                        m.switch(State::Attack(slot), now)?;
                        m.start_robot_jump()?;
                    } else {
                        m.move_to(map, to, dt, now)?;
                    }
                }
            }
        }
        if *casting {
            if !*delivered {
                *delivered = true;
                let team = p.runtime.combat_team();
                let recipient = std::iter::once((&mut *p, team))
                    .chain(
                        apcs.iter_mut()
                            .filter(|a| !a.acknowledged && !a.unsummoning())
                            .map(|a| (&mut a.player, a.team)),
                    )
                    .find(|(actor, group)| {
                        *group == m.team()
                            && !actor.runtime.hp.dead
                            && IsMyControlObject(&actor.runtime)
                            && actor.runtime.network_identity.map(Key::Character)
                                == m.control.target
                    });
                if let Some((p, _)) = recipient {
                    let r = &mut p.runtime;
                    let total = if *hp {
                        crate::numeric::truncate_i32(f64::from(
                            *amount as f32 * r.regeneration_scene.hp_scale as f32,
                        ))
                    } else {
                        *amount
                    };
                    r.damage
                        .delayed
                        .push(Restore::new(*hp, false, total, 0, 500, now));
                    p.effects
                        .recovery
                        .push(RecoveryVisual::from_clip(clip, *hp, r.height, now)?);
                }
            }
            if IsEnd(&m.animation) && party.controller {
                m.exit_summon(now)?;
            }
        }
        Ok(true)
    }
}
impl Monster {
    /// 7CCBCE 跳过普通仇恨选敌，保留恢复目标直到动作完成。
    pub(in crate::dungeon::battle) fn air_healer(&self) -> bool {
        matches!(
            self.air_machine.as_deref().map(|m| &m.body),
            Some(Body::Dropped {
                extra: Extra::Heal { .. },
                ..
            })
        )
    }
    /// 7CD5D9→4C8F20 指定倍率一千，7CD60D→4C9040 取 S6。7CD646 关闭重力，再把 S7 写入 Z。
    pub(super) fn begin_air_drop_motion(&mut self, speed: [i32; 2], now: i32) -> Result<()> {
        self.start_horizontal_slide_at_rate(self.right, speed[0], 0, 1000)?;
        let axes = self
            .attack_motion
            .axes
            .as_mut()
            .context("missing drop motion")?;
        axes[2].velocity = speed[1] as f32;
        axes[2].acceleration_remaining_ms = -1;
        self.last.get_or_insert(now);
        Ok(())
    }

    /// 7CD5C2 的飞行姿势仍用 ETC1。04 校正水平速度时不能切到地面行走动作。
    pub(in crate::dungeon::battle) fn air_drop_falling(&self) -> bool {
        self.attack_motion.extra == Some(1)
            && self.air_machine.as_deref().is_some_and(|m| {
                m.child.is_none() && matches!(&m.body, Body::Dropped { landed: None, .. })
            })
    }

    /// 500596、7CBED0 先检查机体足迹。沿用 520B50 的分轴通行与受阻停速，横向遇墙不影响下落。
    pub(in crate::dungeon::battle) fn advance_air_drop_motion(
        &mut self,
        map: &CNRDMap,
        dt: i32,
    ) -> Result<bool> {
        if self.attack_motion.extra != Some(1) || self.attack_motion.axes.is_none() {
            return Ok(false);
        }
        // 506F77 在首次更新前可能校正出生点。04 交接也使用同一组三轴，不能重新从原始投放点累计。
        if let Some(axes) = &mut self.attack_motion.axes {
            for (axis, position) in axes.iter_mut().zip(self.position) {
                axis.position = position;
            }
        }
        self.fly(map, dt)?;
        if self.position()[2] > 0 {
            return Ok(false);
        }
        self.attack_motion.axes = None;
        Ok(true)
    }
    /// 7CD7C4 的跳跃共用 522BB0，头撞型将 X 速度从 225 提高到 400。
    pub(in crate::dungeon::battle) fn enter_air_drop(&mut self, now: i32) -> Result<()> {
        if !matches!(self.state, State::Attack(_)) {
            return Ok(());
        }
        let Some(Body::Dropped { extra, .. }) =
            self.air_machine.as_deref_mut().map(|m| &mut m.body)
        else {
            return Ok(());
        };
        let heading = if let Extra::Heading { remaining, .. } = extra {
            *remaining -= 1;
            true
        } else {
            false
        };
        if matches!(extra, Extra::Basic) {
            self.native_layer(0, 1000, [0; 2], now)?;
        }
        self.start_robot_jump()?;
        if heading && let Some(axes) = self.attack_motion.axes.as_mut() {
            axes[0].velocity = if self.right { 400. } else { -400. };
        }
        Ok(())
    }
    /// 头撞使用当前 59 实例的 ATK 副本。13h 两端不能一方仍读 MOB 基础行。
    pub(in crate::dungeon::battle) fn air_heading(&self) -> Option<&AttackInfo> {
        if matches!(self.state, State::Attack(_))
            && let Body::Dropped {
                extra: Extra::Heading { attack, .. },
                ..
            } = &self.air_machine.as_ref()?.body
        {
            return Some(attack);
        }
        None
    }
}

impl Monster {
    /// 7CCF4F 只有 +3008 等于一再播 R_BOMB。7CD11F 在两端把已爆炸的来源移出场内。
    pub(super) fn drop_effect(
        &mut self,
        summons: &summon::Registry,
        particles: &mut crate::particle_scene::ParticleScene,
        pos: [i32; 3],
        now: i32,
    ) -> Result<()> {
        self.native.sounds.push("ROBOT_EX_01");
        if self.info.monster_index == 60013 {
            self.native.sounds.push("R_BOMB");
        }
        summons
            .rx78
            .as_ref()
            .context("missing RX-78 visual source")?
            .emit_explosion(particles, pos, self.right, now)?;
        self.set_attack_position([-10000, -10000, 0]);
        Ok(())
    }
}

impl Monster {
    /// 7CD2DB、7CDE58 火焰型在离开落地动作时起算 S4。7CDE8A 复用 RX 的最后一千五百毫秒染色。
    pub(in crate::dungeon::battle) fn air_drop_remaining(&self, now: i32) -> Option<i32> {
        let Body::Dropped {
            landed: Some(start),
            life: Some(life),
            ..
        } = &self.air_machine.as_ref()?.body
        else {
            return None;
        };
        (*life > 0 && self.attack_motion.extra != Some(3))
            .then(|| life.saturating_sub(now.wrapping_sub(*start)))
    }
}
