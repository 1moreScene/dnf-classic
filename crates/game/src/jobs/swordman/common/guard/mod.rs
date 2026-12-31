//! 793EF9 的格挡分段、784D5D 的正面判定及 787C00 的反击。
pub(super) const NORMAL_BLOCK: i32 = 0;
const REFLECT: i32 = 1;
const COUNTER: i32 = 2;

pub(super) const READY: i32 = 0;
pub(in crate::jobs::swordman) const BLOCKED: i32 = 1;

use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::GUARD_SKILL;

use crate::character::movement_control::RateSource;
use crate::combat::target_kind::ObjectFlags;
use crate::global::attack::GetAttackType;
use crate::global::motion::{GetOppositeDirection, GetUniformVelocity, GetVelocity};
use crate::global::object::{GetDirection, GetState, GetXPos, GetZPos, IsMyControlObject};
use crate::global::skill::{GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::skill_use::SkillUseState;
use crate::jobs::swordman::buff::AUTO_GUARD;
use crate::{combat::character_hit::DefenseHit, passive_object::StationaryCreation};
use dnf_protocol::peer::{ObjectPause, PauseObjectPacket};

/// 785135 逆转反击的职业技能号，同时用于学习、消耗和攻击列。
pub(in crate::jobs::swordman) use crate::jobs::constants::swordman::HIT_BACK;

/// 786170..786226 两项均为部分暂停，第一项是反击者，第二项是实际碰撞来源。
fn hit_back_pauses(ids: [[u16; 2]; 2]) -> [ObjectPause; 2] {
    ids.map(|identity| ObjectPause {
        identity,
        kind: 1,
        duration: 200,
    })
}

#[derive(Default)]
pub(super) struct Guard {
    until: Option<i32>,
    reflect_until: Option<i32>,
    last: Option<i32>,
    counter: bool,
    released: bool,
    pub(super) duration: i32,
    dust: bool,
}

impl Techniques {
    /// 786170 两个对象必须按反击者、攻击来源的顺序且均为部分暂停。
    pub(in crate::jobs) fn accepts_pause(r: &CharacterRuntime, pair: &[ObjectPause; 2]) -> bool {
        GetSkillLevel(&r.skills, HIT_BACK) > 0
            && *pair == hit_back_pauses(pair.map(|p| p.identity))
    }

    /// 785135..785259 在格挡失败后独立判定。43E3D0 查攻击者自身的 11h 标志。
    pub(crate) fn hit_back(
        &self,
        r: &CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
        hit: DefenseHit<'_>,
    ) -> Result<bool> {
        let Some(seed) = hit.seed else {
            return Ok(false);
        };
        if !IsMyControlObject(r)
            || r.network_identity.is_none()
            || r.hp.dead
            || !self.loaded.contains(&HIT_BACK)
            || hit.direction == GetDirection(&r.resources)
            || !ObjectFlags(hit.attacker_flags).isMeleeAttack()
            || GetZPos(r) != 0
            || matches!(GetState(&r.action), Action::Damage | Action::Down)
            || !hit.attack.can_combo()
            || r.hit_damage_type() != 0
        {
            return Ok(false);
        }
        let Some(skill) = GetSkill(&r.skills, HIT_BACK).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        env.now_ms = r.resources.now_ms;
        env.controlling = IsMyControlObject(r);
        let chance = GetLevelData(skill, 0, skill.level, Some(env));
        if crate::random::room_random(seed, 0x85b384, 10000) as i32 >= chance.wrapping_mul(100) {
            return Ok(false);
        }
        usage.try_use_skill(
            HIT_BACK,
            Some(skill),
            SkillUseOptions {
                show_alerts: false,
                consume_mp: true,
                consume_items: true,
            },
            env,
        )
    }

    /// 786134..786284 受击后的状态仍允许反击才提交 1B 和优先级二的状态请求。
    pub(crate) fn request_hit_back(
        &self,
        r: &mut CharacterRuntime,
        attacker: [u16; 2],
    ) -> Result<Option<i32>> {
        if !IsMyControlObject(r)
            || r.hp.dead
            || matches!(
                GetState(&r.action),
                Action::Knockback | Action::Damage | Action::Dead
            )
        {
            return Ok(None);
        }
        let Some(id) = r.network_identity else {
            return Ok(None);
        };
        let pair = hit_back_pauses([id, attacker]);
        r.pause_for_hit(pair[0].duration as i32)?;
        r.damage.pauses.push(PauseObjectPacket(pair.to_vec()));
        AddSetStatePacketActiveObject(
            &mut r.queue,
            Action::for_job(State::HitBack),
            vec![GetOppositeDirection(GetDirection(&r.resources)) as i32],
            2,
            true,
        );
        Ok(Some(pair[1].duration as i32))
    }

    /// 787CA5..787DDD 的创建参数和十字节附加数据。短剑和巨剑各有列偏移。
    pub(super) fn guard_data(kind: SwordmanWeapon, v: &mut Values<'_>) -> Option<(i32, [u8; 10])> {
        if v.rank(skill_id::GUARD_SKILL) <= 0 || !v.unlocked(kind, &[(GreatSword, 0), (ShortSword, 1)]) {
            return None;
        }
        let (skill, col) = if kind == GreatSword { (14, 3) } else { (12, 4) };
        let mut data = [0; 10];
        data[..4].copy_from_slice(&(v.level(skill, col + 1) as f32 * 0.1).to_le_bytes());
        data[4..6].copy_from_slice(&(v.level(skill, col + 2) as u16).to_le_bytes());
        data[6..].copy_from_slice(&v.level(skill, col + 3).to_le_bytes());
        Some((v.percent(skill, col) - 100, data))
    }

    /// 784E37..784F65 只有控制者可以使用格挡，失败不提交技能通知。
    fn automatic_guard(
        r: &CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
        seed: u32,
    ) -> Result<bool> {
        if !IsMyControlObject(r)
            || !r.common_skills.active(AUTO_GUARD)
            || r.hp.dead
            || r.hit_damage_type() != 0
            || GetZPos(r) != 0
            || matches!(GetState(&r.action), Action::Damage | Action::Down)
        {
            return Ok(false);
        }
        let Some(skill) = GetSkill(&r.skills, AUTO_GUARD).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        let probability = GetLevelData(skill, 0, skill.level, Some(env));
        let roll = crate::random::room_random(seed, 0x14a6c9a, 10000);
        if roll as i32 >= probability.wrapping_mul(100) {
            return Ok(false);
        }
        env.now_ms = r.resources.now_ms;
        env.controlling = IsMyControlObject(r);
        usage.try_use_skill(
            GUARD_SKILL,
            GetSkill(&r.skills, GUARD_SKILL),
            SkillUseOptions {
                show_alerts: false,
                consume_mp: true,
                consume_items: true,
            },
            env,
        )
    }

    /// 784BB0..784D5D 正面拦截飞行物优先于 STUCK 和普通格挡，计时独立于武器精通。
    pub(crate) fn reflect_guard(
        &self,
        r: &mut CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
        objects: &mut ObjectWorld,
        source: &mut crate::passive_object::PassiveObject,
        contact: crate::collision::CollisionBox,
    ) -> Result<bool> {
        let now = r.resources.now_ms;
        if GetState(&r.action).job::<State>() != Some(State::Guard)
            || self.guard.reflect_until.is_none_or(|end| now.wrapping_sub(end) > 0)
            || !source.is_projectile()
            || source.direction(GetXPos(r)) != GetDirection(&r.resources)
            || r.hp.dead
        {
            return Ok(false);
        }
        if !IsMyControlObject(r) {
            // 只有飞行物实际接触过的格挡者可以从另一席位发送 17。
            source.allow_interception(r.network_identity);
            return Ok(false);
        }
        env.now_ms = now;
        env.controlling = true;
        if !usage.try_use_skill(
            skill_id::REFLECT_GUARD,
            GetSkill(&r.skills, skill_id::REFLECT_GUARD),
            SkillUseOptions { show_alerts: false, consume_mp: true, consume_items: true },
            env,
        )? {
            return Ok(false);
        }
        objects.intercept(source)?;
        AddSetStatePacketActiveObject(
            &mut r.queue,
            Action::for_job(State::Guard),
            vec![
                BLOCKED,
                Self::contact_height(contact),
                REFLECT,
                GetDirection(&r.resources) as i32,
            ],
            0,
            true,
        );
        r.request_wear(9, -1);
        Ok(true)
    }

    /// 784CB0 格挡火花和接收端共用接触框中点的截断高度。
    fn contact_height(contact: crate::collision::CollisionBox) -> i32 {
        crate::numeric::truncate_i32(f64::from(contact.origin[2]) + f64::from(contact.size[2]) * 0.5)
    }

    /// 784D5D..785122 主动格挡先判正面，自动格挡可以转向。两者共用减伤及格挡动作。
    pub(crate) fn defend(
        &self,
        r: &mut CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
        hit: DefenseHit<'_>,
    ) -> Result<Option<i32>> {
        let DefenseHit {
            attack,
            direction,
            contact,
            stuck,
            seed,
            ..
        } = hit;
        if stuck
            || (!attack.can_combo() && attack.damage_reaction == 0)
            || GetSkill(&r.skills, GUARD_SKILL).is_none_or(|s| s.level <= 0)
        {
            return Ok(None);
        }
        let manual = GetState(&r.action).job::<State>() == Some(State::Guard)
            && direction == GetDirection(&r.resources);
        if !manual {
            let Some(seed) = seed else { return Ok(None) };
            if !Self::automatic_guard(r, usage, env, seed)? {
                return Ok(None);
            }
        }
        r.request_wear(9, -1);
        let mut v = Values {
            skills: &r.skills,
            modifier: &mut env.modifier,
        };
        let now = r.resources.now_ms;
        let counter = manual
            && !self.guard.counter
            && !self.guard.released
            && self
                .guard
                .until
                .is_some_and(|end| now.wrapping_sub(end) <= 0)
            && self
                .guard
                .last
                .is_none_or(|t| now.wrapping_sub(t) > v.fixed(skill_id::GUARD_SKILL, 4));
        if IsMyControlObject(r) {
            let height = Self::contact_height(contact);
            AddSetStatePacketActiveObject(
                &mut r.queue,
                Action::for_job(State::Guard),
                vec![BLOCKED, height, if counter { COUNTER } else { NORMAL_BLOCK }, direction as i32],
                0,
                true,
            );
        }
        Ok(Some(match GetAttackType(attack) {
            0 => 100 - v.level(skill_id::GUARD_SKILL, 2),
            1 => 100 - v.level(skill_id::GUARD_SKILL, 3),
            _ => 100,
        }))
    }

    /// 794098、787C3F 先退后进，用相同的速度和时间换算加速度。
    fn slide(r: &mut CharacterRuntime, dir: Direction, speed: i32, ms: i32) -> Result<()> {
        ensure!(ms > 0, "invalid guard time");
        basic::decelerate(r, 0, speed, -1000 * speed / ms)?;
        basic::directions(r, [dir, Direction::Stopped])
    }

    /// 793F32 的四项参数依次为阶段、接触高度、受击类别和方向。
    pub(super) fn enter_guard(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        let [phase, height, mode, dir] = request.arguments[..] else {
            anyhow::bail!("invalid guard arguments")
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&skill_id::GUARD_SKILL)
                && v.rank(skill_id::GUARD_SKILL) > 0
                && matches!((phase, mode), (READY, NORMAL_BLOCK) | (BLOCKED, NORMAL_BLOCK | REFLECT | COUNTER))
                && (mode != REFLECT || v.rank(skill_id::REFLECT_GUARD) > 0)
                && matches!(dir, 0 | 1),
            "invalid guard state"
        );
        let start = GetState(&r.action) != request.state;
        let facing = if dir == 0 {
            Direction::Left
        } else {
            Direction::Right
        };
        let now = r.resources.now_ms;
        if start {
            r.resources.play("SWD_GUARD");
            r.resources.play("SM_GUARD");
            self.guard.counter = false;
            self.guard.released = false;
            self.guard.reflect_until = (phase == READY && v.rank(skill_id::REFLECT_GUARD) > 0)
                .then(|| now.wrapping_add(v.fixed(skill_id::REFLECT_GUARD, 0)));
            self.guard.until =
                if phase == READY && v.unlocked(kind, &[(GreatSword, 0), (ShortSword, 1)]) {
                    Some(now.wrapping_add(v.fixed(skill_id::GUARD_SKILL, 1)))
                } else {
                    None
                };
        }
        self.phase = phase;
        self.guard.duration = if mode == REFLECT {
            100
        } else if phase == BLOCKED {
            v.level(skill_id::GUARD_SKILL, 1)
        } else if start {
            v.fixed(skill_id::GUARD_SKILL, 0)
        } else {
            0
        };
        let speed = if phase == BLOCKED && mode != REFLECT { v.level(skill_id::GUARD_SKILL, 0) } else { 0 };
        if mode == COUNTER {
            self.guard.counter = true;
            self.guard.last = Some(now);
        }
        self.guard.dust = false;
        basic::begin_extra(r, 0, None)?;
        crate::global::motion::SetCurrentDirection(facing, &r.movement, &mut r.resources.facing);
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Fixed as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        if phase == BLOCKED {
            Self::slide(r, GetOppositeDirection(facing), speed, self.guard.duration)?;
            r.resources.play("SWD_GUARDED");
            if mode == REFLECT {
                // 794021 先播放格挡声，794057 再追加刻印。接收者不重复消耗技能。
                super::asura::grant_mark(r, modifier, now)?;
            }
        } else {
            basic::directions(r, [Direction::Stopped; 2])?;
        }
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        let res = &mut r.resources;
        res.motions.seek_frame(phase, now)?;
        res.motions.set_paused(true, now)?;
        if phase == BLOCKED {
            let z = height.clamp(22, 71);
            let dx = GetUniformVelocity(23., 6., z - 22, 49);
            self.attach(res, fx, "guard/spark", 1, [dx, -z])?;
        }
        Ok(())
    }
    /// 787AAD 按移动速度产生烟尘。格挡僵直结束后控制者创建攻击，远端仅重播位移。
    pub(crate) fn advance_guard(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        objects: &mut ObjectWorld,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::Guard) || self.phase != BLOCKED {
            return Ok(());
        }
        if !self.guard.dust && GetVelocity(&r.physics, 0).abs() > 40. {
            self.attach(&r.resources, fx, "guard/dust", 1, [-45, 0])?;
            self.guard.dust = true;
        }
        let now = r.resources.now_ms;
        if r.resources.GetStateTimer() < self.guard.duration {
            return Ok(());
        }
        let facing = GetDirection(&r.resources);
        if !self.guard.counter || self.guard.released {
            if IsMyControlObject(r) {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    GetState(&r.action),
                    vec![READY, 0, NORMAL_BLOCK, facing as i32],
                    0,
                    true,
                );
            }
            return Ok(());
        }
        self.guard.released = true;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let duration = v.fixed(skill_id::GUARD_SKILL, 2);
        let speed = v.fixed(skill_id::GUARD_SKILL, 3);
        let wave = Self::guard_data(kind, &mut v);
        Self::slide(r, facing, speed, duration)?;
        self.guard.duration += duration + 100;
        r.resources.motions.seek_frame(0, now)?;
        if IsMyControlObject(r)
            && let Some((parameter, data)) = wave
        {
            let position = r.position();
            let right = facing == Direction::Right;
            let definition = self
                .objects
                .get(&20039)
                .context("missing guard wave")?
                .clone();
            let id = objects.create_at_level(
                definition,
                position.map(|n| n as f32),
                right,
                now,
                parameter,
            )?;
            let o = objects
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing guard wave instance")?;
            o.apply_creation_data(&data)?;
            if let Some(owner) = r.network_identity {
                o.stationary_creation = Some(Box::new(StationaryCreation::GuardWave(
                    StationaryObjectPacket {
                        identity: o.local_identity(),
                        owner: Some(owner),
                        index: 20039,
                        parameter,
                        data,
                        direction: if right {
                            ObjectDirection::Right
                        } else {
                            ObjectDirection::Left
                        },
                        position: position.map(|v| v as i16),
                    },
                )));
            }
        }
        Ok(())
    }
}
