//! 791A07、5C84E0、783D30。按当前生命和周围异常状态重建被动能力。
use dnf_pvf::equipment::change_status as stat;
use crate::character::casting::args::{CASTING, JUMP_ATTACK, NORMAL, PREPARING};
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::BLOOD_BLAST;
use crate::jobs::constants::swordman::BLEEDING_MASTERY;

use crate::global::animation::Rewind;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetSkillLevel};
use super::*;
use crate::{
    character::active_status::ActiveStatus,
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

/// 78449E 鲜血之忆的上次扫描时刻和范围内出血数。随副本附加效果清空，过房不重置。
#[derive(Default)]
pub(crate) struct BleedingMastery(Option<(i32,usize)>);

impl BleedingMastery {
    /// 78449E 初始化 200 毫秒计时器。仅到期的持有者需要调用方提供本帧的异常对象。
    pub(in crate::jobs) fn status_scan_due(&self, r:&CharacterRuntime, now: i32) -> Option<ActiveStatus> {
        (!r.hp.dead && GetSkillLevel(&r.skills, BLEEDING_MASTERY) > 0
            && self.0
                .is_none_or(|(at, _)| now.wrapping_sub(at) >= 200))
        .then_some(ActiveStatus::Bleeding)
    }

    /// 783E17 检查活动对象、地面距离和出血槽，不按阵营过滤。缓存数量，换装时重读等级列。
    pub(in crate::jobs) fn refresh_scene_passives(
        r:&mut CharacterRuntime, modifier:&mut SkillModifierChain, now:i32, affected:&[[i32;3]],
    ) -> Result<()> {
        let due=r.common_skills.bleeding_mastery.status_scan_due(r,now).is_some();
        let position = r.position();
        let c = &mut r.common_skills;
        c.passive.clear();
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if r.hp.dead || v.rank(skill_id::BLEEDING_MASTERY) <= 0 {
            c.bleeding_mastery.0 = None;
        } else if due {
            let radius = v.fixed(skill_id::BLEEDING_MASTERY, 0) / 2;
            let limit = v.fixed(skill_id::BLEEDING_MASTERY, 1).max(0) as usize;
            let count = affected
                .iter()
                .filter(|&&point| crate::global::motion::GetDistanceObject(position, point, false) <= radius)
                .take(limit)
                .count();
            c.bleeding_mastery.0 = Some((now, count));
        }
        let mut add = |kind, value| {
            c.passive.push(crate::global::status::CreateChangeStatus(kind, false, value))
        };
        if let Some((_, n)) = c.bleeding_mastery.0.filter(|(_, n)| *n > 0) {
            add(stat::STRENGTH, (n as i32 * v.level(skill_id::BLEEDING_MASTERY, 1)) as f32);
            add(stat::STUCK, (n as i32 * v.level(skill_id::BLEEDING_MASTERY, 2)) as f32 * -0.1);
        }
        if !r.hp.dead
            && v.rank(skill_id::PINCH_POWER_UP) > 0
            && let Some((step, total)) = low_health(
                r.hp.value,
                r.attributes.integer("[hp max]")?,
                v.fixed(skill_id::PINCH_POWER_UP, 0),
            )
        {
            for (kind, col) in [(stat::STRENGTH, 0), (stat::STUCK_RESISTANCE, 2)] {
                let num = interpolate_range(
                    v.level(skill_id::PINCH_POWER_UP, col) as f32,
                    v.level(skill_id::PINCH_POWER_UP, col + 1) as f32,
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
    Ok(v.rank(skill_id::DIE_HARD) > 0
        && !r.hp.dead
        && low_health(
            r.hp.value,
            r.attributes.integer("[hp max]")?,
            v.fixed(skill_id::DIE_HARD, 0),
        )
        .is_some())
}

/// 79167F 开启血之狂暴后必须剩余多于一点生命，关闭时只检查已持续时间。
pub(super) fn frenzy_allowed(v: &mut Values<'_>, hp: i32, age: Option<i32>) -> bool {
    match age {
        Some(ms) => ms >= v.fixed(skill_id::FRENZY, 1),
        None => hp > v.level(skill_id::FRENZY, 0) + 1,
    }
}

/// 78F370 吸附阶段持续扣血。快捷键和实际起手都要求血之狂暴生效且生命多于一点。
pub(super) fn rave_allowed(common: &crate::jobs::common::CommonSkills, hp: i32) -> bool {
    common.active(skill_id::FRENZY) && hp > 1
}

/// 78DA10 和 791711 用不同的动作对，均使用原施法速度类别四。
fn blood_args(id: i32, v: &mut Values<'_>) -> [i32; 8] {
    if id == skill_id::HELLBENTER {
        return [PREPARING, NORMAL, id, v.fixed(id, 0), v.fixed(id, 1), 1, JUMP_ATTACK, JUMP_ATTACK];
    }
    if id == skill_id::BLOOD_BLAST {
        return [PREPARING, NORMAL, id, v.level(id, 1), v.fixed(id, 3), 1, JUMP_ATTACK, JUMP_ATTACK];
    }
    let prepare = GetCastTime(&v.skills.skills[&id], v.modifier);
    let motion = i32::from(id == skill_id::DIE_HARD);
    crate::character::casting::Casting::arguments(id, prepare, v.fixed(id, motion), motion)
}

/// 77E7CB 只修正这三项的本次最终冷却，不能修改原始等级表。
pub(crate) fn cool_time(
    r: &CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
    id: i32,
    level: i32,
) -> Result<Option<i32>> {
    if !r.common_skills.active(skill_id::FRENZY) {
        return Ok(None);
    }
    let column = match id {
        skill_id::GRAB_BLAST_BLOOD => 10,
        skill_id::BLOOD_BLAST => 12,
        skill_id::GORE_CROSS => 14,
        _ => return Ok(None),
    };
    let mut v = Values {
        skills: &r.skills,
        modifier: &mut env.modifier,
    };
    if v.rank(skill_id::FRENZY) == 0 {
        return Ok(None);
    }
    let reduction = v.level(skill_id::FRENZY, column);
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
        if id == skill_id::FRENZY {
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

    /// 狂战士的生命门槛在旧动作仍有效时检查，实际扣血留到提交阶段。
    pub(super) fn validate_blood_cast(
        &self, r: &CharacterRuntime, arguments: &[i32], modifier: &mut SkillModifierChain, id: i32,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            !r.hp.dead,
            "unavailable blood skill"
        );
        let args = blood_args(id, &mut v);
        let start = arguments == args;
        ensure!(
            start || arguments == [CASTING],
            "invalid blood cast arguments"
        );
        ensure!(
            id != skill_id::HELLBENTER || r.common_skills.meter.is_none(),
            "active hellbenter"
        );
        if id == skill_id::FRENZY {
            ensure!(!r.common_skills.active(id), "duplicate frenzy");
        }
        if start && IsMyControlObject(r) {
            if id == skill_id::DIE_HARD {
                ensure!(can_recover(r, modifier)?, "invalid hp threshold");
            } else if id == skill_id::FRENZY {
                let cost = v.level(id, 0);
                ensure!(r.hp.value > cost + 1, "insufficient hp");
            }
        }
        Ok(())
    }

    /// 79E11C、79F31A。准备阶段死亡或受击不会挂接释放阶段的附加对象。
    pub(super) fn enter_blood_cast(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
        resolved: crate::character::casting::Casting,
    ) -> Result<()> {
        use crate::character::{equipment_effects::Restore, state::CastingPhase};
        let id = resolved.skill;
        if id == skill_id::FRENZY && resolved.phase == CastingPhase::Preparing && IsMyControlObject(r) {
            let cost = Values { skills: &r.skills, modifier }.level(id, 0);
            r.request_hp(r.hp.value - cost, true)?;
        }
        let cast = resolved.apply(r, ActionEntryRequest::from(request))?;
        let now = r.resources.now_ms;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let change = |kind, value| crate::global::status::CreateChangeStatus(kind, false, value);
        if cast.phase == CastingPhase::Preparing {
            if id == skill_id::BLOOD_BLAST {
                r.resources.play("SM_BLOOD_CAST");
                self.blast = BloodBlast {
                    pending: IsMyControlObject(r),
                    received: 0,
                    origin: r.position(),
                };
            }
            if id == skill_id::FRENZY {
                self.attach(&r.resources, fx, "frenzy/cast", 1, [0; 2])?;
                r.resources.play("SM_FLENSE");
                r.resources.play("FLENSE_GET");
            }
        } else if id == skill_id::BLOOD_BLAST {
            self.blast.pending = false;
        } else if id == skill_id::HELLBENTER {
            self.hell.start(&mut r.common_skills, now, &mut v)?;
            // 5C64CA..5C64E2 在蓄血状态建立时重置两个施法实例，时钟不依赖首次绘制。
            for name in ["hellbenter/cast1", "hellbenter/cast2"] {
                Rewind(&mut fx.animations[self.layers[name]].animation, now)?;
            }
        } else if id == skill_id::DIE_HARD {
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
                    change(stat::PHYSICAL_DEFENSE, v.level(id, 2) as f32),
                    change(stat::HIT_RECOVERY, v.level(id, 3) as f32),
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
                    change(stat::STUCK, v.level(id, 3) as f32 * -0.1),
                    change(stat::HIT_RECOVERY, v.level(id, 4) as f32),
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
            .sustained_for(skill_id::FRENZY, now)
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
    let rate = if r.common_skills.active(skill_id::FRENZY) && v.rank(skill_id::FRENZY) > 0 {
        100 + v.level(skill_id::FRENZY, 11)
    } else {
        100
    };
    let damage = v.damage(skill_id::BLOOD_BLAST, 0) * rate / 100;
    [
        (20010, damage, 0),
        (20009, damage, 50),
        (20031, v.damage(skill_id::BLOOD_BLAST, 2) * rate / 100, 0),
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
            obj.install_blood_blast(&r.skills.skills[&BLOOD_BLAST], modifier)?;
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
            || !self.loaded.contains(&skill_id::BLOOD_BLAST)
            || !r.casting.is_some_and(|c| {
                c.skill == skill_id::BLOOD_BLAST && c.phase == crate::character::state::CastingPhase::Preparing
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
            .install_blood_blast(&r.skills.skills[&BLOOD_BLAST], modifier)?;
        self.blast.received |= 1 << i;
        Ok(true)
    }
}
