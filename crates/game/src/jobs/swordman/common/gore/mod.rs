//! 78E99C、7978FD、7893EE 和 5FC2B0。两次本体挥砍后另行创建十字剑气。

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum GoreStage {
    #[default]
    FirstSlash,
    SecondSlash,
    Emitted,
}

use crate::jobs::constants::swordman as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    character::action_entry::ActionEntryEnvironment, numeric::truncate_i32,
    passive_object::moving::movement,
};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
use dnf_pvf::particle::ParticleDocument;

use crate::jobs::constants::swordman::GORE_CROSS as SKILL;
const INDEX: u16 = 20028;
pub(super) const LAYERS: [&str; 2] = ["gorecross/slash1", "gorecross/slash2"];
type Packet = PassiveObjectPacket<ParticleMovement>;

#[derive(Default)]
pub(super) struct GoreCross {
    pub(super) particle: Option<Arc<ParticleDocument>>,
    stage: GoreStage,
    cost: i32,
    received: bool,
}
impl GoreCross {
    /// 只有学过 63 才消耗 HP。78EA2A 在模式 4 取 44AB70 的类别 2，其他场景走 44ABC0。
    pub(super) fn cost(v: &mut Values<'_>, scale: f64) -> i32 {
        if v.rank(skill_id::BLOODY_VIGOROUS) > 0 {
            truncate_i32(f64::from(v.level(SKILL, 6)) * scale)
        } else {
            0
        }
    }
    /// 79FD10 只读取正在生效的血之狂暴，77DA20 另读技能 90 的等级修正。
    fn bonus(v: &mut Values<'_>, col: i32, active: bool) -> i32 {
        let rate = if active && v.rank(skill_id::FRENZY) > 0 {
            100 + v.level(skill_id::FRENZY, 13)
        } else {
            100
        };
        v.percent(SKILL, col) * rate / 100 - 100
    }
    /// 7895FE 的附加数据顺序是固定伤害、概率、等级、时间、每次伤害。
    fn values(v: &mut Values<'_>, active: bool) -> Result<(i32, Vec<u8>)> {
        let damage = (v.damage(SKILL, 7) * 100)
            .checked_div(v.percent(SKILL, 1))
            .context("invalid gore cross damage")?;
        let bonus = Self::bonus(v, 1, active);
        let mut chance = v.level(SKILL, 2) as f32 * 0.1;
        if v.rank(skill_id::BLOODY_VIGOROUS) > 0 {
            chance += v.fixed(skill_id::BLOODY_VIGOROUS, 0) as f32 * 0.1;
        }
        let mut level = v.level(SKILL, 3);
        if v.rank(skill_id::BLEEDING_MASTERY) > 0 {
            level += v.level(skill_id::BLEEDING_MASTERY, 0);
        }
        let mut data = Vec::with_capacity(18);
        data.extend(damage.to_le_bytes());
        data.extend(chance.to_le_bytes());
        data.extend((level as u16).to_le_bytes());
        data.extend(v.level(SKILL, 4).to_le_bytes());
        data.extend(v.level(SKILL, 5).to_le_bytes());
        Ok((bonus, data))
    }
    /// 78EA53 在普通资源扣除之前检查生命值，不能用这次消耗把自己降到零。
    pub(super) fn request(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        hp: i32,
        scale: f64,
    ) -> Result<bool> {
        if input.match_skill(SKILL)?.is_none() {
            return Ok(false);
        }
        let cost = Self::cost(
            &mut Values {
                skills: input.skills,
                modifier: &mut input.environment.modifier,
            },
            scale,
        );
        if hp <= cost {
            return Ok(false);
        }
        if !input.use_skill(
            SKILL,
            SkillUseOptions {
                show_alerts: true,
                consume_mp: true,
                consume_items: true,
            },
        )? {
            return Ok(false);
        }
        self.cost = cost;
        AddSetStatePacketActiveObject(queue, Action::for_job(State::GoreCross), vec![], 0, true);
        Ok(true)
    }
}
impl Techniques {
    /// 79796C 的主体和两个附加动作使用同一攻速。
    pub(super) fn enter_gore(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&SKILL) && v.rank(SKILL) > 0 && request.arguments.is_empty(),
            "invalid gore cross"
        );
        let bonus = GoreCross::bonus(&mut v, 0, r.common_skills.active(skill_id::FRENZY));
        self.gore.stage = GoreStage::FirstSlash;
        self.gore.received = false;
        basic::begin_motion(r, 25, self.attacks[&24])?;
        r.action.current_attack_skill = SKILL;
        SetCurrentAttackBonusRate(&mut r.resources.motions.attack, bonus);
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.action.SetZAccel(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: vec![],
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        for (i, name) in LAYERS.iter().enumerate() {
            self.attach(&r.resources, fx, name, i as i32 + 1, [0; 2])?;
        }
        r.resources.play("R_TSLASH");
        r.resources.play("SM_GORECROSS");
        Ok(())
    }

    /// 789402 第二次挥砍在第 6 帧重新安装 24 号攻击。第二层 ANI 播完才发射。
    pub(crate) fn advance_gore(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &PlayerEffects,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let cost = std::mem::take(&mut self.gore.cost);
        if cost > 0 {
            if r.network_identity.is_some() {
                r.request_hp(r.hp.value - cost, true)?;
            } else {
                r.assign_hp(r.hp.value - cost, false);
            }
        }
        if GetState(&r.action).job::<State>() != Some(State::GoreCross) {
            return Ok(());
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let active = r.common_skills.active(skill_id::FRENZY);
        if self.gore.stage == GoreStage::FirstSlash
            && r.resources
                .current_motion()
                .and_then(|(_, m)| GetAnimationFrameIndex(m))
                .is_some_and(|i| i >= 6)
        {
            r.resources.install_attack_info(Some(self.attacks[&24]))?;
            SetCurrentAttackBonusRate(
                &mut r.resources.motions.attack,
                GoreCross::bonus(&mut v, 0, active),
            );
            r.resources.play("R_TSLASH");
            self.gore.stage = GoreStage::SecondSlash;
        } else if self.gore.stage == GoreStage::SecondSlash && IsEnd(&fx.animations[self.layers[LAYERS[1]]].animation) {
            self.gore.stage = GoreStage::Emitted;
            if IsMyControlObject(r) {
                let (parameter, data) = GoreCross::values(&mut v, active)?;
                let right = GetDirection(&r.resources) == Direction::Right;
                let mut pos = r.position();
                pos[0] += if right { 85 } else { -85 };
                pos[2] += 82;
                let doc = self
                    .gore
                    .particle
                    .clone()
                    .context("missing gore cross particle")?;
                let packet = Packet {
                    owner: r.network_identity.unwrap_or([u16::MAX, 0]),
                    secondary: [u16::MAX, 0],
                    index: INDEX,
                    parameter,
                    identity: [0; 2],
                    motion: movement(&doc, pos, right)?,
                    data,
                };
                world.skill_motion(
                    self.objects[&INDEX].clone(),
                    doc,
                    packet,
                    r.resources.now_ms,
                    false,
                )?;
            }
        }
        Ok(())
    }

    /// 同步之前按当前技能资料重新计算所有字段，拒绝同次施放重复创建。
    pub(super) fn receive_gore(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let p = Packet::decode_particle(body)?;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let Some(doc) = self.gore.particle.clone() else {
            return Ok(false);
        };
        if self.gore.received
            || IsMyControlObject(r)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || Some(p.owner) != r.network_identity
            || p.secondary != [u16::MAX, 0]
            || v.rank(SKILL) <= 0
            || GetState(&r.action).job::<State>() != Some(State::GoreCross)
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
            || p.motion != movement(&doc, p.motion.position, p.motion.right)?
        {
            return Ok(false);
        }
        let (damage, data) = GoreCross::values(&mut v, r.common_skills.active(skill_id::FRENZY))?;
        if damage != p.parameter || data != p.data {
            return Ok(false);
        }
        world.skill_motion(self.objects[&INDEX].clone(), doc, p, now, true)?;
        self.gore.received = true;
        Ok(true)
    }
}
