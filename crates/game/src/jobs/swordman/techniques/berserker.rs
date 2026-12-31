//! 791A07、5C84E0、783D30。按当前生命和周围异常状态重建被动能力。
use crate::global::animation::Rewind;
use crate::global::object::{GetDirection, GetState, IsMyControlObject, getJob};
use crate::global::skill::{GetCastTime, GetSkillLevel};
use super::*;
use crate::{
    character::active_status::ActiveStatus,
    jobs::player::PlayerCharacter,
    numeric::truncate_i32,
    random::interpolate_range,
};

/// 5C8521 先将百分数写回单精度，再把阈值差放大一千倍截断。
fn low_health(hp: i32, max: i32, threshold: i32) -> Option<(i32, i32)> {
    if hp <= 0 || max <= 0 || threshold <= 0 {
        return None;
    }
    let percent = hp as f32 * 100. / max as f32;
    (percent <= threshold as f32).then(|| {
        (
            truncate_i32((f64::from(threshold) - f64::from(percent)) * 1000.),
            threshold * 1000,
        )
    })
}

impl PlayerCharacter {
    /// 78449E 初始化 200 毫秒计时器。仅到期的持有者需要调用方提供本帧的异常对象。
    pub fn status_scan_due(&self, now: i32) -> Option<ActiveStatus> {
        let r = &self.runtime;
        (getJob(&self.skill_environment) == 0
            && !r.hp.dead
            && GetSkillLevel(&r.skills, 90) > 0
            && r.common_skills
                .status_scan
                .is_none_or(|(at, _)| now.wrapping_sub(at) >= 200))
        .then_some(ActiveStatus::Bleeding)
    }

    /// 783E17 检查活动对象、地面距离和出血槽，不按阵营过滤。缓存数量，换装时重读等级列。
    pub fn refresh_scene_passives(&mut self, now: i32, affected: &[[i32; 3]]) -> Result<()> {
        if getJob(&self.skill_environment) != 0 {
            return Ok(());
        }
        let due = self.status_scan_due(now).is_some();
        let r = &mut self.runtime;
        let position = r.position();
        let c = &mut r.common_skills;
        c.passive.clear();
        let mut v = Values {
            skills: &r.skills,
            modifier: &mut self.skill_environment.modifier,
        };
        if r.hp.dead || v.rank(90) <= 0 {
            c.status_scan = None;
        } else if due {
            let radius = v.fixed(90, 0) / 2;
            let limit = v.fixed(90, 1).max(0) as usize;
            let count = affected
                .iter()
                .filter(|&&point| crate::global::motion::GetDistanceObject(position, point, false) <= radius)
                .take(limit)
                .count();
            c.status_scan = Some((now, count));
        }
        let mut add = |kind, value| {
            c.passive.push(crate::global::status::CreateChangeStatus(kind, false, value))
        };
        if let Some((_, n)) = c.status_scan.filter(|(_, n)| *n > 0) {
            add(0, (n as i32 * v.level(90, 1)) as f32);
            add(33, (n as i32 * v.level(90, 2)) as f32 * -0.1);
        }
        if !r.hp.dead
            && v.rank(19) > 0
            && let Some((step, total)) = low_health(
                r.hp.value,
                r.attributes.integer("[hp max]")?,
                v.fixed(19, 0),
            )
        {
            for (kind, col) in [(0, 0), (27, 2)] {
                let num = interpolate_range(
                    v.level(19, col) as f32,
                    v.level(19, col + 1) as f32,
                    step,
                    total,
                );
                add(kind, truncate_i32(num) as f32);
            }
        }
        Ok(())
    }
}

/// 78D94B 的施放门槛和血气唤醒共用当前生命百分数。
pub(super) fn can_recover(r: &CharacterRuntime, modifier: &mut SkillModifierChain) -> Result<bool> {
    let mut v = Values {
        skills: &r.skills,
        modifier,
    };
    Ok(v.rank(34) > 0
        && !r.hp.dead
        && low_health(
            r.hp.value,
            r.attributes.integer("[hp max]")?,
            v.fixed(34, 0),
        )
        .is_some())
}

/// 79167F 开启血之狂暴后必须剩余多于一点生命，关闭时只检查已持续时间。
pub(super) fn frenzy_allowed(v: &mut Values<'_>, hp: i32, age: Option<i32>) -> bool {
    match age {
        Some(ms) => ms >= v.fixed(76, 1),
        None => hp > v.level(76, 0) + 1,
    }
}

/// 78F370 吸附阶段持续扣血。快捷键和实际起手都要求血之狂暴生效且生命多于一点。
pub(super) fn rave_allowed(common: &crate::jobs::common::CommonSkills, hp: i32) -> bool {
    common.active(76) && hp > 1
}

/// 78DA10 和 791711 用不同的动作对，均使用原施法速度类别四。
fn blood_args(id: i32, v: &mut Values<'_>) -> [i32; 8] {
    if id == 85 {
        return [0, 0, id, v.fixed(id, 0), v.fixed(id, 1), 1, 3, 3];
    }
    if id == 24 {
        return [0, 0, id, v.level(id, 1), v.fixed(id, 3), 1, 3, 3];
    }
    let prepare = GetCastTime(&v.skills.skills[&id], v.modifier);
    let motion = i32::from(id == 34);
    [0, 0, id, prepare, v.fixed(id, motion), motion, 4, 4]
}

/// 77E7CB 只修正这三项的本次最终冷却，不能修改原始等级表。
pub(crate) fn cool_time(
    r: &CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
    id: i32,
    level: i32,
) -> Result<Option<i32>> {
    if !r.common_skills.active(76) {
        return Ok(None);
    }
    let column = match id {
        31 => 10,
        24 => 12,
        64 => 14,
        _ => return Ok(None),
    };
    let mut v = Values {
        skills: &r.skills,
        modifier: &mut env.modifier,
    };
    if v.rank(76) == 0 {
        return Ok(None);
    }
    let reduction = v.level(76, column);
    Ok(Some(
        (r.skills.skills[&id].cool_time(level, Some(&mut env.owner()))? - reduction).max(0),
    ))
}

impl Techniques {
    /// 79167F 再次使用血之狂暴不消耗 MP 和材料。
    pub(super) fn request_blood_cast(
        &self,
        id: i32,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        common: &crate::jobs::common::CommonSkills,
        now: i32,
        hp: i32,
    ) -> Result<bool> {
        if input.match_skill(id)?.is_none() {
            return Ok(false);
        }
        let mut v = Values {
            skills: input.skills,
            modifier: &mut input.environment.modifier,
        };
        if id == 76 {
            let age = common.sustained_for(id, now);
            if !frenzy_allowed(&mut v, hp, age) {
                return Ok(false);
            }
            if age.is_some() {
                return input.use_skill(id, SkillUseOptions::NO_COST);
            }
        }
        let args = blood_args(id, &mut v);
        basic::request_matched_skill(input, queue, id, Action::Casting, &args)
    }

    /// 79E11C、79F31A。准备阶段死亡或受击不会挂接释放阶段的附加对象。
    pub(super) fn enter_blood_cast(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
        id: i32,
    ) -> Result<()> {
        use crate::character::{casting::Casting, equipment_effects::Restore, state::CastingPhase};
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&id) && v.rank(id) > 0 && !r.hp.dead,
            "unavailable blood skill"
        );
        let args = blood_args(id, &mut v);
        let start = request.arguments.as_slice() == args;
        ensure!(
            start || request.arguments == [1],
            "invalid blood cast arguments"
        );
        ensure!(
            id != 85 || r.common_skills.meter.is_none(),
            "active hellbenter"
        );
        if id == 76 {
            ensure!(!r.common_skills.active(id), "duplicate frenzy");
        }
        if start && IsMyControlObject(r) {
            if id == 34 {
                ensure!(can_recover(r, modifier)?, "invalid hp threshold");
            } else if id == 76 {
                let cost = v.level(id, 0);
                ensure!(r.hp.value > cost + 1, "insufficient hp");
                r.request_hp(r.hp.value - cost, true)?;
            }
        }
        let cast = Casting::enter_with_rate(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
            args[7],
            args[5],
        )?;
        let now = r.resources.now_ms;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let change = |kind, value| crate::global::status::CreateChangeStatus(kind, false, value);
        if cast.phase == CastingPhase::Preparing {
            if id == 24 {
                r.resources.play("SM_BLOOD_CAST");
                self.blast = BloodBlast {
                    pending: IsMyControlObject(r),
                    received: 0,
                    origin: r.position(),
                };
            }
            if id == 76 {
                self.attach(&r.resources, fx, "frenzy/cast", 1, [0; 2])?;
                r.resources.play("SM_FLENSE");
                r.resources.play("FLENSE_GET");
            }
        } else if id == 24 {
            self.blast.pending = false;
        } else if id == 85 {
            self.hell.start(&mut r.common_skills, now, &mut v)?;
            // 5C64CA..5C64E2 在蓄血状态建立时重置两个施法实例，时钟不依赖首次绘制。
            for name in ["hellbenter/cast1", "hellbenter/cast2"] {
                Rewind(&mut fx.animations[self.layers[name]].animation, now)?;
            }
        } else if id == 34 {
            for name in ["pinchhpregen1", "pinchhpregen2"] {
                self.attach(&r.resources, fx, name, 1, [0; 2])?;
            }
            r.damage.delayed.push(Restore::new(
                true,
                false,
                v.level(id, 0),
                0,
                v.level(id, 1),
                now,
            ));
            r.common_skills.timed_changes(
                id,
                now,
                v.level(id, 4),
                vec![
                    change(5, v.level(id, 2) as f32),
                    change(34, v.level(id, 3) as f32),
                ],
            );
        } else {
            self.attach(&r.resources, fx, "frenzy/blast", 1, [0; 2])?;
            r.resources.play("FLENSE_CHARGE");
            let drain = (f64::from(v.level(id, 1))
                * r.regeneration_scene.hp_scale
                * f64::from(0.1f32)) as f32;
            r.common_skills.sustain(
                id,
                now,
                drain,
                vec![
                    change(33, v.level(id, 3) as f32 * -0.1),
                    change(34, v.level(id, 4) as f32),
                ],
            );
        }
        Ok(())
    }
}

impl Techniques {
    /// 5C3800 由持续效果自身计时，换招不重置。250 毫秒后启动 Buff 和主体单色叠绘。
    pub(crate) fn advance_frenzy_visual(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let Some(&slot) = self.layers.get("frenzy/buff") else {
            return Ok(());
        };
        let effect = &mut fx.animations[slot];
        fx.body_overlay = None;
        let now = r.resources.now_ms;
        let Some(t) = r
            .common_skills
            .sustained_for(76, now)
            .map(|t| t - 250)
            .filter(|t| *t >= 0 && !r.hp.dead)
        else {
            effect.attached = false;
            return Ok(());
        };
        if !effect.attached {
            effect.animation.seek_elapsed(t, now)?;
            effect.attached = true;
        }
        // 4A2510 每半周期折返。原单色值 FF0000FF 以低字节为红色。
        let alpha = if t < 500 {
            t * 80 / 500
        } else {
            let phase = (t - 500) % 1000;
            80 - phase.min(1000 - phase) * 40 / 500
        };
        if alpha > 0 {
            fx.body_overlay = Some((5, [255, 0, 0, alpha as u8]));
        }
        Ok(())
    }
}

/// 79DF84 同一次准备各创建一次中心、外圈及初始波，保留施法起点核对重放。
#[derive(Default)]
pub(super) struct BloodBlast {
    pub(super) pending: bool,
    received: u8,
    origin: [i32; 3],
}

/// 79E01A、79E0B3 都应用技能 76 的等级列十一，初始波另用等级列二。
fn blast_specs(r: &CharacterRuntime, modifier: &mut SkillModifierChain) -> [(u16, i32, i32); 3] {
    let mut v = Values {
        skills: &r.skills,
        modifier,
    };
    let rate = if r.common_skills.active(76) && v.rank(76) > 0 {
        100 + v.level(76, 11)
    } else {
        100
    };
    let damage = v.damage(24, 0) * rate / 100;
    [
        (20010, damage, 0),
        (20009, damage, 50),
        (20031, v.damage(24, 2) * rate / 100, 0),
    ]
}

impl Techniques {
    /// 本地和接收端经同一个对象初始化函数装入原始 ATK、浮空和命中计时。
    pub(super) fn emit_blast(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        self.blast.pending = false;
        let now = r.resources.now_ms;
        for (index, parameter, y) in blast_specs(r, modifier) {
            let mut pos = self.blast.origin;
            // 79E072 的第六实参经 4FA973、4FA97F 加到 Y，Z 取第七实参。
            pos[1] += y;
            let id = world.create_at_level(
                self.objects[&index].clone(),
                pos.map(|v| v as f32),
                GetDirection(&r.resources) == Direction::Right,
                now,
                parameter,
            )?;
            let obj = world
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing blood blast")?;
            obj.install_blood_blast(&r.skills.skills[&24], modifier)?;
            if let Some(owner) = r.network_identity {
                let packet = StationaryObjectPacket {
                    owner: Some(owner),
                    identity: obj.local_identity(),
                    index,
                    parameter,
                    position: pos.map(|v| v as i16),
                    direction: if obj.motion.right {
                        ObjectDirection::Right
                    } else {
                        ObjectDirection::Left
                    },
                    data: [],
                };
                obj.stationary_creation = Some(Box::new(
                    crate::passive_object::StationaryCreation::Empty(packet, [u16::MAX, 0]),
                ));
            }
        }
        Ok(())
    }

    /// 接收端按本次施法的三种身份逐一校验，拒绝重复或伪造的攻击参数。
    pub(super) fn receive_blast(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let p = StationaryObjectPacket::<0>::decode_with_secondary(body, [u16::MAX, 0])?;
        if IsMyControlObject(r)
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || GetState(&r.action) != Action::Casting
            || !self.loaded.contains(&24)
            || !r.casting.is_some_and(|c| {
                c.skill == 24 && c.phase == crate::character::state::CastingPhase::Preparing
            })
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
        {
            return Ok(false);
        }
        let Some(i) = blast_specs(r, modifier)
            .iter()
            .position(|&(index, damage, y)| {
                let mut pos = self.blast.origin;
                pos[1] += y;
                p.index == index && p.parameter == damage && p.position.map(i32::from) == pos
            })
        else {
            return Ok(false);
        };
        if self.blast.received & (1 << i) != 0 {
            return Ok(false);
        }
        let id = world.create_stationary(
            self.objects[&p.index].clone(),
            p.position.map(i32::from),
            p.direction.initial_right(),
            p.parameter,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing blood replica")?
            .install_blood_blast(&r.skills.skills[&24], modifier)?;
        self.blast.received |= 1 << i;
        Ok(true)
    }
}
