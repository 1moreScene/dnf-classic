//! CNFighter 状态 35、43、44。05 共用角色入口，13 只在实际碰撞源为本体时触发派生。
use crate::global::skill::GetSkillLevel;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::FighterState as State;
use crate::{
    action::{Command, Key},
    attack::AttackActiveStatus,
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        active_status::ActiveStatus,
        damage::DamageRuntime,
        motion_player::AttackSelection,
        movement::MovementDirection as Direction,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::{CharacterState, GravityMode},
    },
    collision::CollisionBox,
    combat::{hit_direction::HitDirectionContext, target_kind::TargetKind},
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::{ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
use dnf_pvf::Archive;
use std::{cell::Cell, rc::Rc, sync::Arc};
mod target;
pub(crate) use target::Target;
use target::Web;
#[cfg(test)]
#[path = "strikes_test.rs"]
mod tests;

pub(super) const WEB: i32 = 52;
const BLOCK: i32 = 60;
const STING: i32 = 75;
pub(in crate::jobs) const BRICK_SUB: u16 = 21013;

/// +268 的活动受体。普通角色和怪物分别提供当前受击框、分类、位置及同一个硬直记录。
pub(crate) struct Contact<'a> {
    pub damage: &'a mut DamageRuntime,
    pub kind: TargetKind,
    pub can_pull: bool,
    pub accepts: bool,
    pub x: i32,
    pub facing: Direction,
}

pub(in crate::jobs) struct BrawlerStrikes {
    attacks: [u32; 3],
    first: usize,
    template: Arc<ObjectDefinition>,
    brick_probability: f32,
    brick_hit: bool,
    pending: Option<StationaryObjectPacket<12>>,
    web: Option<Rc<Cell<Web>>>,
    retired: Vec<std::rc::Weak<Cell<Web>>>,
    web_sounds: [bool; 2],
}

impl BrawlerStrikes {
    /// 6F0C42、6F79FC、6F7C8C 分别取 CHR 的第 19/35/36 个额外动作，+104 层号从原参数读取。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut Vec<EffectAnimation>,
        start: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        for i in [19, 35, 36] {
            r.resources.motions.load_extra(pvf, i, now)?;
        }
        let mut attack = |i| {
            r.resources
                .load_attack(pvf, AttackSelection::Extra(i))?
                .context("missing Brawler ATK")
        };
        let first = super::strikes::layers(
            pvf,
            fx,
            &[
                "character/fighter/effect/animation/blockbusterglow.ani",
                "character/fighter/effect/animation/blockbusterblock1.ani",
                "character/fighter/effect/animation/blockbusterblock2.ani",
                "character/fighter/effect/animation/throwweblineardodge.ani",
                "character/fighter/effect/animation/throwwebnormal.ani",
                "character/fighter/effect/animation/hiddenstingpin.ani",
                "character/fighter/effect/animation/hiddenstingdrop.ani",
            ],
            now,
            start,
        )?;
        for (layer, order) in fx[start + first..].iter_mut().zip([2, 1, -1, 1, 2, 1, 2]) {
            layer.layer = order;
        }
        Ok(Self {
            attacks: [attack(17)?, attack(22)?, attack(23)?],
            first,
            template: Arc::new(ObjectDefinition::load(pvf, BRICK_SUB.into())?),
            brick_probability: 0.,
            brick_hit: false,
            pending: None,
            web: None,
            retired: Vec::new(),
            web_sounds: [false; 2],
        })
    }

    /// 仅在格斗家的三个原状态号下消费本模块的数据。
    pub(super) fn handles(state: CharacterState) -> bool {
        matches!(
            state.job::<State>(),
            Some(State::BlockBuster | State::ThrowWeb | State::HiddenSting)
        )
    }

    /// 6EA215 与 6EBFD0 两段输入分别检查 0/11/8 和 0/11/8/12/55，强制等级由 DCEC58 统一处理。
    pub(super) fn process(
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        q: &mut StateRequestQueue,
    ) -> Result<bool> {
        let ground = matches!(
            c.state,
            CharacterState::Standing | CharacterState::Running | CharacterState::NormalAttack
        );
        if ground
            && basic::request_skill(input, q, WEB, CharacterState::for_job(State::ThrowWeb), &[])?
        {
            return Ok(true);
        }
        if !ground
            && c.state != CharacterState::DashAttack
            && c.state.job::<State>() != Some(State::DashAfterDash)
        {
            return Ok(false);
        }
        Ok(basic::request_skill(
            input,
            q,
            BLOCK,
            CharacterState::for_job(State::BlockBuster),
            &[],
        )? || basic::request_skill(
            input,
            q,
            STING,
            CharacterState::for_job(State::HiddenSting),
            &[],
        )?)
    }

    /// 6F0E3D、6F7A81、6F7E3A。普通等级列、固定伤害、562760 末参 13 按原调用分别处理。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let (id, motion, i, rate, layers) = match req.state.job::<State>() {
            Some(State::BlockBuster) => (BLOCK, 19, 0, 2, 0..3),
            Some(State::ThrowWeb) => (WEB, 35, 1, 3, 3..5),
            Some(State::HiddenSting) => (STING, 36, 2, 3, 5..6),
            _ => anyhow::bail!("invalid Brawler state"),
        };
        ensure!(
            req.arguments.is_empty() && GetSkillLevel(&r.skills, id) > 0,
            "invalid Brawler input"
        );
        basic::begin_motion(r, motion, self.attacks[i])?;
        r.action.current_attack_skill = id;
        let skill = &r.skills.skills[&id];
        let atk = &mut r.resources.motions.attack;
        match id {
            BLOCK => {
                SetCurrentAttackBonusRate(
                    atk,
                    GetLevelData(skill, 0, skill.level, Some(m)).wrapping_sub(100),
                );
                self.brick_probability = GetLevelData(skill, 1, skill.level, Some(m)) as f32 * 0.1;
                let slot = &mut atk.active_status[0];
                slot.probability = self.brick_probability;
                slot.level = GetLevelData(skill, 2, skill.level, Some(m));
                slot.duration = GetLevelData(skill, 3, skill.level, Some(m));
                self.brick_hit = false;
                self.pending = None;
                r.resources.play("FT_BLOCKBUSTER");
                r.resources.play("FT_LEAP_BUFF");
            }
            WEB => {
                SetCurrentAttackPower(atk, GetPower(skill, 2, Some(m)) as f32);
                let slot = &mut atk.active_status[0];
                slot.probability = GetLevelData(skill, 0, skill.level, Some(m)) as f32;
                slot.level = GetLevelData(skill, 1, skill.level, Some(m));
                slot.duration = GetLevelData(skill, 4, skill.level, Some(m));
                self.web_sounds = [false; 2];
                self.web = Some(Rc::new(Cell::new(Web::new(GetAttackBonusRate(
                    skill,
                    5,
                    Some(m),
                )))));
                r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
            }
            _ => {
                SetCurrentAttackPower(atk, GetPower(skill, 0, Some(m)) as f32);
                crate::global::attack::SetChangeStatusIntoAttackInfoWithEtc(
                    atk,
                    0,
                    AttackActiveStatus {
                        status: ActiveStatus::Bleeding as i32,
                        probability: (GetLevelData(skill, 2, skill.level, Some(m)) / 10) as f32,
                        level: GetLevelData(skill, 5, skill.level, Some(m)),
                        duration: GetLevelData(skill, 3, skill.level, Some(m)),
                        parameters: vec![GetAttackBonusRate(skill, 4, Some(m))],
                    },
                );
                r.resources.play("HS_ATK");
            }
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.movement.SetStaticSpeedInfo(
            [rate; 2],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, req)?;
        fx.attach_melee_range(
            r,
            1.,
            [0; 2],
            self.first + layers.start..self.first + layers.end,
        )
    }

    /// 6E32E3 的两次出网语音分帧触发。两端均更新动作时钟，只有控制席发回站立的 05。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if body.finished {
            if IsMyControlObject(r) {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
        } else if let Some(web) = &self.web {
            if let Some((_, clock)) = r.resources.current_motion() {
                let percent =
                    GetSkill(&r.skills, WEB).map_or(0, |s| GetAttackBonusRate(s, 5, Some(m)));
                web.set(Web::motion(clock, percent));
            }
            if GetCurrentFrameIndex(&body) >= 2 && !self.web_sounds[0] {
                self.web_sounds[0] = true;
                r.resources.play("FT_NET");
                r.resources.play("NET_OUT");
            } else if GetCurrentFrameIndex(&body) >= 5 && !self.web_sounds[1] {
                self.web_sounds[1] = true;
                r.resources.play("FT_NET_PULL");
                r.resources.play("NET_IN");
            }
        }
        Ok(())
    }

    /// 6ECC33 在离开时按静态列 0 启动已束缚目标的独立计时。动作被打断也走这里。
    pub(super) fn leave(&mut self, r: &CharacterRuntime, m: &mut SkillModifierChain) {
        if let Some(web) = self.web.take() {
            let delay = GetSkill(&r.skills, WEB).map_or(0, |s| GetIntData(s, 0, Some(m)));
            web.set(web.get().exit(r.resources.now_ms, delay));
            if Rc::strong_count(&web) > 1 {
                self.retired.push(Rc::downgrade(&web));
            }
        }
        self.pending = None;
    }

    /// 6E0C49 生成 4FA3A0 的定点参数。概率按单精度存盘，其余两列是完整有符号整数。
    fn brick_packet(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        bounds: CollisionBox,
    ) -> StationaryObjectPacket<12> {
        let s = &r.skills.skills[&BLOCK];
        let mut data = [0; 12];
        data[..4]
            .copy_from_slice(&(GetLevelData(s, 5, s.level, Some(m)) as f32 * 0.1).to_le_bytes());
        data[4..8].copy_from_slice(&GetLevelData(s, 6, s.level, Some(m)).to_le_bytes());
        data[8..].copy_from_slice(&GetLevelData(s, 7, s.level, Some(m)).to_le_bytes());
        StationaryObjectPacket {
            index: BRICK_SUB,
            parameter: GetPower(s, 4, Some(m)),
            owner: r.network_identity,
            identity: [u16::MAX, 0],
            position: bounds.center().map(|v| v as i16),
            direction: ObjectDirection::Neutral,
            data,
        }
    }

    /// 64D970 和 64D850 的攻击参数与模板分离，副本不重复发布 15。
    fn spawn(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<12>,
    ) -> Result<()> {
        let binding = (!IsMyControlObject(r)).then_some((p.identity[0], Some(p.identity[1])));
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.template.clone(),
                master: p.owner.map(Key::Character),
                level: p.parameter,
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            r.resources.now_ms,
            binding,
        )?;
        let obj = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNBlockBusterSub")?;
        obj.apply_creation_data(&p.data)?;
        if IsMyControlObject(r) && p.owner.is_some() {
            obj.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    index: p.index,
                    owner: p.owner,
                    parameter: p.parameter,
                    position: p.position,
                    identity: p.identity,
                    direction: p.direction,
                    data: [],
                },
                p.data.to_vec(),
            )));
        }
        Ok(())
    }

    /// 13 的首次实际命中锁定双方同一交集中心，校验无误才消费该次 15 的登记。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
    ) -> Result<bool> {
        let Some(expected) = &self.pending else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || GetState(&r.action).job::<State>() != Some(State::BlockBuster)
            || p.index != BRICK_SUB
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.owner == Some(p.identity)
            || p.direction != expected.direction
            || p.position != expected.position
            || p.parameter != expected.parameter
            || p.data.as_slice() != expected.data
            || !w.permits_creation(p.owner.map(Key::Character), p.index.into())
        {
            return Ok(false);
        }
        let mut packet = expected.clone();
        packet.identity = p.identity;
        self.spawn(r, w, packet)?;
        self.pending = None;
        Ok(true)
    }
}

impl PlayerCharacter {
    /// 只为当前状态真正使用 +268 附加效果的角色查询额外防御响应。
    pub(crate) fn brawler_striking(&self) -> bool {
        self.fighter.is_some() && BrawlerStrikes::handles(GetState(&self.runtime.action))
    }
    /// 6DF0D4 对本次目标重设眩晕概率，6E0BE8、6E0FE8、6E10BD 分别执行同一 +268 的三段回调。
    pub(crate) fn brawler_contact(
        &mut self,
        bounds: CollisionBox,
        stuck: bool,
        damage_percent: i32,
        target: Option<Contact<'_>>,
    ) -> Result<()> {
        let Some(f) = &mut self.fighter else {
            return Ok(());
        };
        f.brawler_strikes.onAttack_BrawlerStrikes(&mut self.runtime, &mut self.skill_environment.modifier,
            &mut self.effects, &mut self.objects, bounds, stuck, damage_percent, target)
    }
}

impl BrawlerStrikes {
    /// +268 各分支按实际碰撞源检查背击、STUCK、防御和受体类别。砖袭只登记首个有效子物件。
    #[allow(non_snake_case)]
    fn onAttack_BrawlerStrikes(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        bounds: CollisionBox,
        stuck: bool,
        damage_percent: i32,
        target: Option<Contact<'_>>,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let id = match GetState(&r.action).job::<State>() {
            Some(State::BlockBuster) => {
                let back = target.as_ref().is_some_and(|t| {
                    HitDirectionContext::back_attack(
                        &r.resources.motions.attack,
                        r.hit_direction_at(t.x),
                        t.facing,
                    )
                });
                let scale = if back {
                    f64::from(GetIntData(GetSkill(&r.skills, BLOCK).context("missing BlockBuster")?, 0, Some(m)))
                        * f64::from(0.01_f32)
                } else {
                    1.
                };
                r.resources.motions.attack.active_status[0].probability =
                    (f64::from(self.brick_probability) * scale) as f32;
                if stuck || damage_percent <= 0 || self.brick_hit {
                    return Ok(());
                }
                let packet = BrawlerStrikes::brick_packet(r, m, bounds);
                if IsMyControlObject(r) {
                    if world
                        .permits_creation(packet.owner.map(Key::Character), BRICK_SUB.into())
                    {
                        self.spawn(r, world, packet)?;
                    }
                } else {
                    self.pending = Some(packet);
                }
                self.brick_hit = true;
                BLOCK
            }
            Some(State::ThrowWeb) => {
                if let Some(Contact {
                    damage,
                    can_pull,
                    accepts,
                    ..
                }) = target
                    && !stuck
                    && accepts
                    && let Some(web) = &self.web
                {
                    let [x, y, _] = r.position();
                    let dx = if GetDirection(&r.resources) == Direction::Right {
                        50
                    } else {
                        -50
                    };
                    damage
                        .brawler
                        .attach_web(web.clone(), [x + dx, y], now, can_pull);
                }
                return Ok(());
            }
            Some(State::HiddenSting) => {
                r.resources.play("HS_HIT");
                let Some(Contact { damage, kind, .. }) = target else {
                    return Ok(());
                };
                effects
                    .attach_melee_range(r, 1., [0; 2], self.first + 6..self.first + 7)?;
                let s = GetSkill(&r.skills, STING).context("missing HiddenSting")?;
                let duration = GetAttackBonusRate(s, 1, Some(m));
                let column = match kind {
                    TargetKind::Hell | TargetKind::Boss => Some(2),
                    TargetKind::Special => Some(1),
                    TargetKind::HumanArmor => Some(3),
                    _ => None,
                };
                let duration = column.map_or(duration, |i| {
                    duration.wrapping_mul(GetIntData(s, i, Some(m))) / 100
                });
                damage
                    .brawler
                    .attach_sting(GetIntData(s, 0, Some(m)), duration, now);
                STING
            }
            _ => return Ok(()),
        };
        if let Some(shake) = GetSkill(&r.skills, id).context("missing Fighter contact skill")?.shake_screen(-1) {
            world.outputs.push((
                0,
                r.position(),
                GetDirection(&r.resources) == Direction::Right,
                Command::Shake(shake),
            ));
        }
        Ok(())
    }
}
