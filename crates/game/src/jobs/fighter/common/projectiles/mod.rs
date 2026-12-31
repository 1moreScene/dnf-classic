//! 6E9D42、6EA0F8 的普通施法。创建点分别由念气波出手附层和抛沙主体推进。
use crate::character::casting::args as cast_arg;
use crate::character::state::CastingStyle;
use crate::jobs::constants::fighter as skill_id;
use crate::jobs::constants::fighter::THROW_SAND_SKILL;
use crate::jobs::constants::fighter::BLIND_TOLERANCE_UP;

use crate::global::animation::{GetAnimationFrameIndex, GetCurrentFrameIndex, IsEnd};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    action::Key,
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{
            CastingSkillValues, PlayerSkillControl, PlayerSkillInput, PlayerSkillValues,
        },
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState, PauseKind},
    },
    jobs::player::{EffectAnimation, PlayerEffects},
    passive_object::{
        ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation, moving,
    },
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket};
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::sync::Arc;

use super::nen_attack::NEN_CANNON;
pub(super) use crate::jobs::constants::fighter::ENERGY_BALL_SKILL;
pub(in crate::jobs) const ENERGY_BALL: u16 = 21002;
pub(in crate::jobs) const THROW_SAND: u16 = 21004;

pub(in crate::jobs) struct Projectiles {
    energy: Arc<ObjectDefinition>,
    motion: Arc<ParticleDocument>,
    sand: Arc<ObjectDefinition>,
    first_layer: usize,
    emitted: bool,
    pub(in crate::jobs) nen: super::nen_attack::NenAttack,
}

impl Projectiles {
    /// 6F674B/6F6795 缓存准备及出手两层。运行时学习技能不需要重建角色。
    pub(in crate::jobs) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        melee_start: usize,
    ) -> Result<Self> {
        Casting::load_pair(pvf, r, 0)?;
        Casting::load_pair(pvf, r, 1)?;
        let first_layer = effects.len() - melee_start;
        for path in [
            "character/fighter/effect/animation/energyball/cast.ani",
            "character/fighter/effect/animation/energyball/shoot.ani",
        ] {
            effects.push(EffectAnimation::cached(pvf, path, 1, r.resources.now_ms)?);
        }
        Ok(Self {
            energy: ObjectDefinition::load(pvf, ENERGY_BALL.into())?.into(),
            motion: moving::load_motion(pvf, "character/fighter/particle/energyball.ptl")?,
            sand: ObjectDefinition::load(pvf, THROW_SAND.into())?.into(),
            first_layer,
            emitted: false,
            nen: super::nen_attack::NenAttack::load(pvf, r, effects, melee_start)?,
        })
    }

    /// 6E9D03/6EA0B3 经过公共允许位和消耗后读取两段时长，准备不抢跑出手效果。
    pub(in crate::jobs) fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !control.controlling
            || control.pause_kind == PauseKind::Full
            || (!matches!(
                control.state,
                CharacterState::Standing
                    | CharacterState::Running
                    | CharacterState::NormalAttack
                    | CharacterState::DashAttack
            ) && control.state.job::<super::FighterState>()
                != Some(super::FighterState::DashAfterDash))
        {
            return Ok(false);
        }
        for id in [ENERGY_BALL_SKILL, skill_id::THROW_SAND_SKILL, skill_id::KIKOUKEN, skill_id::LIGHTNING_DRAGON] {
            if id >= skill_id::SAJAHU
                && !matches!(
                    control.state,
                    CharacterState::Standing | CharacterState::Running
                )
            {
                continue;
            }
            let matched = if id == ENERGY_BALL_SKILL {
                self.nen.keys.matched(input, id)?
            } else {
                input.match_skill(id)?.is_some()
            };
            if !matched || !input.use_skill(id, SkillUseOptions::STANDARD)? {
                continue;
            }
            if id == skill_id::LIGHTNING_DRAGON {
                return Ok(AddSetStatePacketActiveObject(
                    queue,
                    CharacterState::for_job(super::FighterState::LightningDragon),
                    vec![],
                    1,
                    true,
                ));
            }
            let args = if id == ENERGY_BALL_SKILL || id == skill_id::KIKOUKEN {
                vec![
                    cast_arg::PREPARING,
                    cast_arg::NORMAL,
                    id,
                    input.casting_time(id)?,
                    input.static_skill_data(id, 0)?,
                    1,
                    cast_arg::CAST,
                    cast_arg::FIXED,
                ]
            } else {
                vec![
                    cast_arg::PREPARING,
                    cast_arg::NORMAL,
                    id,
                    input.static_skill_data(id, 0)?,
                    input.static_skill_data(id, 1)?,
                    0,
                    cast_arg::ATTACK,
                    cast_arg::ATTACK,
                ]
            };
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::Casting,
                args,
                1,
                true,
            ));
        }
        Ok(false)
    }

    /// 6E9D42 念气波只在持有蓄念炮时附加蓄力百分比，普通投掷不读取该字段。
    pub(super) fn resolve_cast(
        &self, r: &CharacterRuntime, args: &[i32], id: i32,
    ) -> Result<Casting> {
        if let [cast_arg::CASTING, amount] = args {
            ensure!(
                id == ENERGY_BALL_SKILL && *amount >= 0
                    && r.casting.is_some_and(|c| c.phase == CastingPhase::Preparing)
                    && GetSkillLevel(&r.skills, NEN_CANNON) > 0,
                "invalid EnergyBall charge"
            );
            return Casting::resolve_job(r, &args[..1]);
        }
        ensure!(matches!(id, ENERGY_BALL_SKILL | skill_id::THROW_SAND_SKILL | skill_id::SAJAHU | skill_id::KIKOUKEN) && matches!(args,
            [cast_arg::PREPARING, cast_arg::NORMAL, ENERGY_BALL_SKILL | skill_id::KIKOUKEN, _, _, 1, cast_arg::CAST, cast_arg::FIXED] | [cast_arg::PREPARING, cast_arg::NORMAL, skill_id::THROW_SAND_SKILL, _, _, 0, cast_arg::ATTACK, cast_arg::ATTACK]
            | [cast_arg::PREPARING, cast_arg::NORMAL, skill_id::SAJAHU, _, _, 2, cast_arg::CAST, cast_arg::CAST] | [cast_arg::CASTING]), "invalid Fighter projectile casting");
        Casting::resolve_job(r, args)
    }

    /// 4E8AED 先装 CHR。6F66BA 按技能和阶段挂层、复位一次标志并播放语音。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut request: ActionEntryRequest,
        resolved: Option<Casting>,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        quality: usize,
    ) -> Result<()> {
        if resolved.is_none_or(|cast| matches!(cast.skill, skill_id::SAJAHU | skill_id::KIKOUKEN)) {
            return self.nen.enter(r, request, resolved, effects, modifier, world, quality);
        }
        let resolved = resolved.context("missing Fighter projectile")?;
        let id = resolved.skill;
        let charge = if let [cast_arg::CASTING, amount] = request.arguments.as_slice() {
            let charge = (*amount).min(100) as u8;
            request.arguments.truncate(1);
            charge
        } else { 0 };
        let cast = resolved.apply(r, request)?;
        self.emitted = false;
        if id == ENERGY_BALL_SKILL {
            self.nen.reset_charge(charge);
            if !IsMyControlObject(r) && cast.phase == CastingPhase::Casting {
                self.nen.incoming = Some(charge);
            }
            effects.phase(r, self.first_layer + cast.phase.native_code() as usize)?;
            if charge == 100 {
                r.resources.play("FT_NEN_CANNON_SHOT");
                self.advance(r, world, effects, modifier)?;
            } else if cast.phase == CastingPhase::Casting {
                r.resources.play("FT_NENTAN");
            }
        } else if cast.phase == CastingPhase::Casting {
            r.resources.play("FT_HELLTER");
            r.resources.play("HELLTER");
        }
        Ok(())
    }

    /// 6E2E4F..6E2FA2 只允许控制者在首次到达出手帧时创建，附层已越过末帧也要补发。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let Some(cast) = r.casting.filter(|c| {
            c.item_style == CastingStyle::Normal && matches!(c.skill, ENERGY_BALL_SKILL | skill_id::THROW_SAND_SKILL) && c.phase == CastingPhase::Casting
        }) else {
            return Ok(());
        };
        if self.emitted
            || GetState(&r.action) != CharacterState::Casting
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
        {
            return Ok(());
        }
        let ready = if cast.skill == ENERGY_BALL_SKILL {
            let animation = &effects
                .melee_layer_mut(self.first_layer + 1)
                .context("missing EnergyBall shoot layer")?
                .animation;
            self.nen.charge == 100
                || IsEnd(animation)
                || GetAnimationFrameIndex(animation).is_some_and(|frame| frame >= 2)
        } else {
            r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|b| b.finished || GetCurrentFrameIndex(&b) >= 1)
        };
        if !ready {
            return Ok(());
        }
        self.emitted = true;
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let owner = r.network_identity;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let mut position = r.position();
        let [distance, height] = if cast.skill == ENERGY_BALL_SKILL {
            [if self.nen.charge == 100 { -3 } else { 93 }, 63]
        } else {
            [65, 50]
        };
        position[0] += if right { distance } else { -distance };
        position[2] += height;
        if cast.skill == ENERGY_BALL_SKILL {
            let (doc, packet) =
                self.charged_packet(r, modifier, position, right, self.nen.charge)?;
            if world.permits_creation(owner.map(Key::Character), ENERGY_BALL.into()) {
                world.skill_motion(self.energy.clone(), doc, packet, r.resources.now_ms, false)?;
            }
        } else {
            self.spawn_sand(
                r,
                world,
                modifier,
                StationaryObjectPacket {
                    owner,
                    identity: [u16::MAX, 0],
                    index: THROW_SAND,
                    parameter: r.skills.skills[&THROW_SAND_SKILL].level,
                    position: position.map(|n| n as i16),
                    direction: right.into(),
                    data: [],
                },
                false,
            )?;
        }
        Ok(())
    }

    /// 6D9650 只在发射时限制 05 传来的比例，基础伤害分母仍是技能 12 的原始值。
    pub(in crate::jobs) fn charged_packet(
        &self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        position: [i32; 3],
        right: bool,
        amount: u8,
    ) -> Result<(Arc<ParticleDocument>, PassiveObjectPacket<ParticleMovement>)> {
        let skill = GetSkill(&r.skills, ENERGY_BALL_SKILL)
            .filter(|s| s.level > 0)
            .context("unlearned EnergyBall")?;
        let rank = skill.level;
        let mut doc = self.motion.as_ref().clone();
        doc.life = Some(GetLevelData(skill, 0, rank, Some(modifier)));
        crate::global::particle::SetSpeedToMoveParticle(&mut doc, 0, GetIntData(skill, 1, Some(modifier)));
        let percent = GetLevelData(skill, 1, rank, Some(modifier));
        let fixed = crate::jobs::basic::normalized_power(percent, GetPower(skill, 7, Some(modifier)))
            .context("invalid EnergyBall damage divisor")?;
        let mut scale = GetLevelData(skill, 4, rank, Some(modifier));
        let mut gain = 100;
        let mut chance =
            (f64::from(GetLevelData(skill, 2, rank, Some(modifier))) * f64::from(0.1f32)) as f32;
        if let Some(passive) = GetSkill(&r.skills, BLIND_TOLERANCE_UP).filter(|s| s.level > 0) {
            chance = (f64::from(chance)
                * f64::from(GetIntData(passive, 1, Some(modifier)))
                * f64::from(0.1f32)) as f32;
        }
        if amount != 0 {
            let extra = GetSkill(&r.skills, NEN_CANNON)
                .filter(|s| s.level > 0)
                .context("unlearned EnergyBallCharge")?;
            ensure!(amount <= 100, "invalid charge amount");
            let lerp = |n: i32| {
                GetUniformVelocity(0.,
                    n as f32,
                    i32::from(amount),
                    100)
            };
            let value = |i, m: &mut SkillModifierChain| GetLevelData(extra, i, extra.level, Some(m));
            doc.life = doc.life.map(|n| n.wrapping_add(lerp(value(2, modifier))));
            gain += lerp(value(0, modifier));
            if amount == 100 {
                let speed = doc.axes[0].first[0].wrapping_mul(100 + value(3, modifier)) / 100;
                crate::global::particle::SetSpeedToMoveParticle(&mut doc, 0, speed);
            } else {
                scale = scale.wrapping_mul(100 + lerp(GetIntData(extra, 0, Some(modifier)))) / 100;
            }
            chance = (f64::from(chance)
                + crate::random::interpolate_range(
                    0.,
                    (value(1, modifier) as f32) * 0.1,
                    i32::from(amount),
                    100,
                )) as f32;
        }
        let mut data = vec![amount];
        data.extend((scale as u16).to_le_bytes());
        data.extend(chance.to_le_bytes());
        data.extend((GetLevelData(skill, 3, rank, Some(modifier)) as u16).to_le_bytes());
        data.extend(GetLevelData(skill, 5, rank, Some(modifier)).to_le_bytes());
        // 6D9A70 与 6D97FC 使用同一个倍率，感电的独立伤害也会随蓄力变化。
        data.extend(
            (GetLevelData(skill, 6, rank, Some(modifier)).wrapping_mul(gain) / 100).to_le_bytes(),
        );
        data.extend((fixed as f32).to_le_bytes());
        let packet = PassiveObjectPacket {
            owner: r.network_identity.unwrap_or([u16::MAX, 0]),
            identity: [u16::MAX, 0],
            secondary: [u16::MAX, 0],
            index: ENERGY_BALL,
            parameter: (percent.wrapping_mul(gain) / 100).wrapping_sub(100),
            motion: moving::movement(&doc, position, right)?,
            data,
        };
        Ok((Arc::new(doc), packet))
    }

    /// 944F0D 按接收者已有技能和 PTL 参数逐字段校验，避免冒用另一份等级或伤害。
    pub(in crate::jobs) fn receive_energy(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        packet: PassiveObjectPacket<ParticleMovement>,
    ) -> Result<bool> {
        if GetSkillLevel(&r.skills, ENERGY_BALL_SKILL) <= 0
            || !world.permits_creation(r.network_identity.map(Key::Character), ENERGY_BALL.into())
        {
            return Ok(false);
        }
        let Some(&amount) = packet.data.first() else {
            return Ok(false);
        };
        if amount > 100
            || self.nen.incoming != Some(amount)
            || (amount != 0 && GetSkillLevel(&r.skills, NEN_CANNON) <= 0)
        {
            return Ok(false);
        }
        let (doc, expected) = self.charged_packet(
            r,
            modifier,
            packet.motion.position,
            packet.motion.right,
            amount,
        )?;
        if packet.motion != expected.motion
            || packet.data != expected.data
            || packet.parameter != expected.parameter
            || packet.secondary != expected.secondary
        {
            return Ok(false);
        }
        world.skill_motion(self.energy.clone(), doc, packet, r.resources.now_ms, true)?;
        self.nen.incoming = None;
        Ok(true)
    }

    /// 656DB0 在绑定来源后读取施放等级。两端均从来源修正链计算抛沙的攻击及失明。
    pub(in crate::jobs) fn spawn_sand(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        packet: StationaryObjectPacket<0>,
        peer: bool,
    ) -> Result<bool> {
        let master = r.network_identity.map(Key::Character);
        if !world.permits_creation(master, THROW_SAND.into()) || !packet.direction.horizontal() {
            return Ok(false);
        }
        let Some(skill) =
            GetSkill(&r.skills, THROW_SAND_SKILL).filter(|s| s.level > 0 && s.level == packet.parameter)
        else {
            return Ok(false);
        };
        let attack = self.sand.sand_attack(skill, modifier)?;
        let id = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.sand.clone(),
                level: packet.parameter,
                master,
            },
            packet.position.map(i32::from),
            packet.direction.initial_right(),
            r.resources.now_ms,
            peer.then_some((packet.identity[0], Some(packet.identity[1]))),
        )?;
        let object = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing ThrowSand")?;
        object.attack = Some(attack);
        if !peer && packet.owner.is_some() {
            object.stationary_creation =
                Some(Box::new(StationaryCreation::Additional(packet, Vec::new())));
        }
        Ok(true)
    }
}

#[cfg(test)]
include!("projectiles_test.rs");
