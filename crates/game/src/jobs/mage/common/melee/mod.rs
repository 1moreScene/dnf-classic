//! 741CFF..7420FE 的鞭挞和落花掌。攻击表、蓄力附层和独立命中特效分别管理。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::mage::{self as skill_id, HAND_STRIKE, WHIP_SKILL};

use crate::global::animation::{
    AnimationSetPause, CurrentAnimationProc, GetCurrentFrameIndex, ProcAnimation, Rewind,
    SetAnimationCurrentTimeByFrame,
};
use crate::global::attack::{
    GetCurrentAttackBonusRate, GetCustomAttackInfo, SetCurrentAttackBonusRate,
    SetCurrentAttackPower, SetCurrentAttacknBackForce, SetCurrentAttacknUpForce,
    SetCustomDamageType,
};
use crate::global::motion::{GetOppositeDirection, GetUniformVelocity};
use crate::global::object::{GetDirection, GetState, GetXPos, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
/// 741E05、747D98 共用状态 25 的首参数，回身只由强袭流星打使用。
pub(super) mod hand_strike {
    pub(in crate::jobs::mage) const PREPARE: i32 = 0;
    pub(in crate::jobs::mage) const RELEASE: i32 = 1;
    pub(in crate::jobs::mage) const RETURN: i32 = 2;
}

use super::{MageState, caster::{Caster, ChargeVisual}};
use crate::{
    attack::AttackInfo,
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_control::PlayerSkillControl,
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::EffectClip,
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::collections::BTreeSet;
mod character_body;
pub(crate) const PALM_BODY:u16=23029;

struct Palm {
    attack: u32,
    layer: usize,
    body: std::sync::Arc<crate::passive_object::ObjectDefinition>,
    wall: std::sync::Arc<AttackInfo>,
}

/// 736B6A…736CDA，普通与满蓄使用同一个 CNBodyHit，只有满蓄追加最后一个 WORD。
pub(crate) struct PalmHit {
    pub definition: std::sync::Arc<crate::passive_object::ObjectDefinition>,
    pub wall: std::sync::Arc<AttackInfo>,
    pub data: Vec<u8>,
}
struct Whip {
    enemy: u32,
    monster: AttackInfo,
    character: AttackInfo,
    swing: usize,
    hit: EffectClip,
    power: std::sync::Arc<crate::particle_scene::GraphicSource>,
}

/// 754980 → 5DA560。友军状态共享持续时间、分组上限及独立 PTL，怪物另有三项 AI 变化。
pub(crate) struct WhipEffect {
    pub duration: i32,
    pub limit: usize,
    pub changes: Vec<dnf_pvf::equipment::ChangeStatus>,
    pub warlike: i32,
    pub sight: i32,
    pub chance: f32,
    pub power: std::sync::Arc<crate::particle_scene::GraphicSource>,
}

#[derive(Clone, Copy)]
enum Hand {
    Start,
    Charging { start: i32, full: bool },
    Released { held: i32 },
}

#[derive(Default)]
pub(in crate::jobs) struct Melee {
    /// 受击者分别创建身体碰撞，同一掌可以击飞多个角色。
    bodies: std::collections::BTreeMap<[u16; 2], character_body::Flight>,
    keys: ChargeInput,
    palm: Option<Palm>,
    whip: Option<Whip>,
    hand: Option<Hand>,
    limit: i32,
    sounded: bool,
}

/// 7479DB、748576 的 +104 都安装在前景层，时钟只归当前技能。
fn layer(a: &Archive, effects: &mut PlayerEffects, path: &'static str, now: i32) -> Result<usize> {
    let i = effects.animations.len();
    effects.animations.push(EffectAnimation::cached(a, path, 1, now)?);
    Ok(i)
}

/// 主体速度由 4BC 设置，重新进入起手时重建附层时钟和 73BEEB 覆盖的透明度。
fn start(r: &CharacterRuntime, effect: &mut EffectAnimation) -> Result<()> {
    let now = r.resources.now_ms;
    Rewind(&mut effect.animation, now)?;
    effect.animation.set_speed(r.resources.animation_percent)?;
    ProcAnimation(&mut effect.animation, now)?;
    effect.attached = true;
    effect.alpha = None;
    Ok(())
}

/// 747C48 和 736C18 共用 43F720，有符号差值通过原有限插值截断。
fn interpolate(low: i32, high: i32, held: i32, limit: i32) -> i32 {
    GetUniformVelocity(low as f32, high as f32, held, limit)
}

/// 747C48..747D8E 的固定攻击力经浮点除法归一，和 73963E 的整数除法不同。
fn palm_attack(
    attack: &mut AttackInfo,
    s: &CNRDSkill,
    m: &mut SkillModifierChain,
    held: i32,
    limit: i32,
) -> Result<()> {
    let percent = interpolate(
        GetAttackBonusRate(s, 0, Some(m)),
        GetAttackBonusRate(s, 1, Some(m)),
        held,
        limit,
    );
    let fixed = interpolate(
        GetPower(s, 8, Some(m)),
        GetPower(s, 9, Some(m)),
        held,
        limit,
    );
    ensure!(percent != 0, "zero HandStrike damage ratio");
    SetCurrentAttackBonusRate(attack, percent.wrapping_sub(100));
    SetCurrentAttackPower(attack, fixed as f32 * 100. / percent as f32);
    SetCurrentAttacknBackForce(attack, GetLevelData(s, 2, s.level, Some(m)));
    SetCurrentAttacknUpForce(attack, GetLevelData(s, 3, s.level, Some(m)));
    Ok(())
}

impl Melee {
    /// 身体绑定的 UID 只在当前房间有效，跨房清除待确认命中和已登记对象的引用。
    pub(in crate::jobs) fn leave_room(&mut self) {
        self.bodies.clear();
    }

    /// 747922、7485AF 的 CHR 表。三种鞭挞 ATK 共享本次动作的命中历史。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        caster: &mut Caster,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if self.palm.is_none() && GetSkillLevel(&r.skills, HAND_STRIKE) > 0 {
            r.resources.motions.load_extra(a, 4, now)?;
            caster.load_group(a, r, effects, 4)?;
            let body = crate::passive_object::ObjectDefinition::load(a, PALM_BODY.into())?;
            self.palm = Some(Palm {
                attack: r
                    .resources
                    .load_attack(a, AttackSelection::Extra(3))?
                    .context("missing HandStrike ATK")?,
                layer: layer(
                    a,
                    effects,
                    "character/mage/effect/animation/handstrike.ani",
                    now,
                )?,
                wall: GetCustomAttackInfo(&body, a, 0)?
                    .context("missing HandStrike wall ATK")?
                    .into(),
                body: body.into(),
            });
        }
        if self.whip.is_none() && GetSkillLevel(&r.skills, WHIP_SKILL) > 0 {
            r.resources.motions.load_extra(a, 5, now)?;
            self.whip = Some(Whip {
                enemy: r
                    .resources
                    .load_attack(a, AttackSelection::Extra(6))?
                    .context("missing WhipToEnemy ATK")?,
                monster: r
                    .resources
                    .motions
                    .attack_resource(a, AttackSelection::Extra(4))?
                    .context("missing WhipToMonster ATK")?
                    .clone(),
                character: r
                    .resources
                    .motions
                    .attack_resource(a, AttackSelection::Extra(5))?
                    .context("missing WhipToCharacter ATK")?
                    .clone(),
                swing: layer(
                    a,
                    effects,
                    "character/mage/effect/animation/whiptomonsterswing.ani",
                    now,
                )?,
                hit: EffectClip::load(a, "character/mage/effect/animation/whiptomonsterhit.ani")?,
                power: crate::global::particle::CreateParticleCreater(
                    a,
                    "common/commoneffect/particle/attackpowerup.ptl",
                )?,
            });
        }
        Ok(())
    }

    /// 按住的显示时间从主体到达第七帧算起，已松键的出手段不再接受蓄力。
    pub(in crate::jobs) fn skill_hold(&self, r: &CharacterRuntime) -> Option<SkillHold> {
        GetSkill(&r.skills, HAND_STRIKE).filter(|s| s.level > 0)?;
        Some(match self.hand {
            Some(Hand::Start) => SkillHold::active(0, self.limit),
            Some(Hand::Charging { start, .. }) => SkillHold::active(
                ChargeTime::elapsed(&r.resources).wrapping_sub(start),
                self.limit,
            ),
            _ => SkillHold::default(),
        })
    }

    /// 741E05 保存发动键组；742005 只在达到第七帧后检查松手，满蓄并不自动释放。
    pub(super) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let state = CharacterState::for_job(MageState::HandStrike);
        if c.state == state {
            if let Some(Hand::Charging { start, .. }) = self.hand
                && !self.keys.held(input, held, res)
            {
                let elapsed = ChargeTime::elapsed(res).wrapping_sub(start).max(0);
                return Ok(AddSetStatePacketActiveObject(
                    queue,
                    state,
                    vec![hand_strike::RELEASE, elapsed],
                    0,
                    true,
                ));
            }
            return Ok(false);
        }
        if matches!(c.state, CharacterState::Standing | CharacterState::Running)
            && basic::request_skill(
                input,
                queue,
                skill_id::WHIP_SKILL,
                CharacterState::for_job(MageState::Swing),
                &[skill_id::WHIP_SKILL],
            )?
        {
            return Ok(true);
        }
        if (basic::ground_skill_allowed(c) || c.state.job::<MageState>() == Some(MageState::Thrust))
            && self.keys.matched(input, HAND_STRIKE)?
        {
            return basic::request_matched_skill(input, queue, skill_id::HAND_STRIKE, state, &[hand_strike::PREPARE, HAND_STRIKE]);
        }
        Ok(false)
    }

    /// 两种起手都停止平面移动，鞭挞取来源 3 的跳跃攻击速度，落花掌取攻击速度并叠加等级列四。
    pub(super) fn stop(r: &mut CharacterRuntime, source: i32, speed: f32) -> Result<()> {
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement.SetStaticSpeedInfo(
            [source; 2],
            [1000; 2],
            [speed; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [MovementDirection::Stopped; 2])
    }

    /// 747919、747A29 只解释职业状态的原始参数。接收者不从本地设备重新采样按键。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        caster: &Caster,
    ) -> Result<bool> {
        let now = r.resources.now_ms;
        match entry.state.job::<MageState>() {
            Some(MageState::Swing) => {
                ensure!(entry.arguments == [skill_id::WHIP_SKILL], "invalid Whip arguments");
                let w = self.whip.as_ref().context("Whip not loaded")?;
                basic::begin_motion(r, 5, w.enemy)?;
                let s = GetSkill(&r.skills, WHIP_SKILL)
                    .filter(|s| s.level > 0)
                    .context("Whip not learned")?;
                let a = &mut r.resources.motions.attack;
                let percent =
                    GetCurrentAttackBonusRate(a).wrapping_add(GetAttackBonusRate(s, 8, Some(m)));
                let fixed = GetPower(s, 9, Some(m));
                SetCurrentAttackBonusRate(a, percent.wrapping_sub(100));
                a.damage += crate::jobs::basic::normalized_power(percent, fixed)
                    .context("invalid Whip damage ratio")? as f32;
                let pause = a
                    .hit_integer
                    .wrapping_add(GetLevelData(s, 12, s.level, Some(m)));
                crate::global::attack::SetCurrentAttackeHitStunTime(a, pause);
                Self::stop(r, 3, 1.)?;
                basic::finish_motion(r, entry)?;
                start(r, &mut effects.animations[w.swing])?;
                self.sounded = false;
            }
            Some(MageState::HandStrike) => {
                let p = self.palm.as_ref().context("HandStrike not loaded")?;
                ensure!(
                    GetSkillLevel(&r.skills, HAND_STRIKE) > 0,
                    "HandStrike not learned"
                );
                match entry.arguments.as_slice() {
                    [hand_strike::PREPARE, HAND_STRIKE] => {
                        basic::begin_extra(r, 4, None)?;
                        let s = &r.skills.skills[&HAND_STRIKE];
                        let bonus = GetLevelData(s, 4, s.level, Some(m));
                        self.limit = GetIntData(s, 2, Some(m));
                        ensure!(self.limit > 0, "invalid HandStrike duration");
                        Self::stop(r, 2, (1. + f64::from(bonus) * f64::from(0.001_f32)) as f32)?;
                        basic::finish_motion(r, entry)?;
                        start(r, &mut effects.animations[p.layer])?;
                        self.hand = Some(Hand::Start);
                    }
                    [hand_strike::RELEASE, elapsed] if *elapsed >= 0 => {
                        let held = *elapsed;
                        ensure!(
                            r.action.state == entry.state
                                && matches!(self.hand, Some(Hand::Start | Hand::Charging { .. })),
                            "HandStrike release outside preparation"
                        );
                        caster.detach(effects);
                        r.resources.stop_sound_group(17);
                        let backward = IsMyControlObject(r)
                            && r.resources.input_directions[0]
                                == GetOppositeDirection(GetDirection(&r.resources));
                        basic::begin_motion(r, 4, p.attack)?;
                        let s = &r.skills.skills[&HAND_STRIKE];
                        palm_attack(&mut r.resources.motions.attack, s, m, held, self.limit)?;
                        let full = held >= self.limit;
                        let mut speed = GetIntData(s, 0, Some(m));
                        if full {
                            speed = speed.wrapping_add(GetIntData(s, 5, Some(m)));
                        }
                        let decel = GetIntData(s, 1, Some(m));
                        if backward {
                            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
                        } else {
                            basic::decelerate(r, 0, speed, decel)?;
                        }
                        basic::directions(
                            r,
                            [GetDirection(&r.resources), MovementDirection::Stopped],
                        )?;
                        if full {
                            SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
                        }
                        r.resources.play("PALM_FLASH");
                        r.resources.play("R_WZ_PALMFLASH");
                        entry.reset_body_motion = false;
                        basic::finish_motion(r, entry)?;
                        r.resources.motions.set_paused(false, now)?;
                        r.resources.motions.seek_frame(8, now)?;
                        CurrentAnimationProc(&mut r.resources.motions, now)?;
                        let fx = &mut effects.animations[p.layer];
                        AnimationSetPause(&mut fx.animation, false, now)?;
                        SetAnimationCurrentTimeByFrame(&mut fx.animation, 8, now)?;
                        ProcAnimation(&mut fx.animation, now)?;
                        fx.alpha = None;
                        fx.attached = true;
                        self.hand = Some(Hand::Released { held });
                    }
                    _ => anyhow::bail!("invalid HandStrike arguments"),
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 743940、743796 撤除原技能自身的层和受击覆盖。中断后不允许遗留释放请求。
    pub(super) fn clear_if_left(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        caster: &Caster,
    ) -> Result<()> {
        let state = GetState(&r.action).job::<MageState>();
        // CNMage 的 24 与 25 也可由碎霸和强袭流星打占用，换主体本身就结束旧附层。
        let motion = r.resources.current_motion().map(|(body, _)| body.index);
        if (state != Some(MageState::Swing) || motion != Some(5))
            && let Some(w) = &self.whip
        {
            effects.animations[w.swing].attached = false;
        }
        if (state != Some(MageState::HandStrike) || motion != Some(4))
            && let Some(hand) = self.hand.take()
        {
            if let Some(p) = &self.palm {
                effects.animations[p.layer].attached = false;
            }
            match hand {
                Hand::Charging { .. } => {
                    caster.detach(effects);
                    r.resources.stop_sound_group(17);
                }
                Hand::Released { held } if held >= self.limit => SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// 73BDD9 暂停主体和附层；计时器由命中停顿统一扣时，未松键前只切换一次满蓄层。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        caster: &Caster,
    ) -> Result<()> {
        let Some(snapshot) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        match GetState(&r.action).job::<MageState>() {
            Some(MageState::Swing) => {
                if GetCurrentFrameIndex(&snapshot) >= 3 && !self.sounded {
                    r.resources.play("LESSON_START");
                    r.resources.play("R_WZ_LESSON_START");
                    self.sounded = true;
                }
            }
            Some(MageState::HandStrike) => {
                let p = self.palm.as_ref().context("HandStrike not loaded")?;
                let elapsed = ChargeTime::elapsed(&r.resources);
                if matches!(self.hand, Some(Hand::Start)) && GetCurrentFrameIndex(&snapshot) >= 7 {
                    r.resources.motions.set_paused(true, now)?;
                    let fx = &mut effects.animations[p.layer];
                    SetAnimationCurrentTimeByFrame(&mut fx.animation, 7, now)?;
                    AnimationSetPause(&mut fx.animation, true, now)?;
                    caster.show_group(r, effects, 4, ChargeVisual::Charging, [0, -106])?;
                    self.hand = Some(Hand::Charging {
                        start: elapsed,
                        full: false,
                    });
                }
                if let Some(Hand::Charging { start, full }) = self.hand {
                    if !full && elapsed.wrapping_sub(start) >= self.limit {
                        caster.show_group(r, effects, 4, ChargeVisual::Full, [0, -106])?;
                        self.hand = Some(Hand::Charging { start, full: true });
                    }
                    let phase = crate::animation::triangle_phase(elapsed as u64, 150)?;
                    effects.animations[p.layer].alpha =
                        Some(interpolate(150, 255, phase as i32, 150) as u8);
                    return Ok(());
                }
            }
            _ => return Ok(()),
        }
        if snapshot.finished && IsMyControlObject(r) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 只为已加载 23029 资源的角色同步飞行，收招后仍要等被击飞者恢复。
    pub(crate) fn palm_loaded(&self) -> bool {
        self.profession.mage().is_some_and(|m| m.melee.palm.is_some())
    }
    /// 交由本次释放的落花掌读取实际蓄力和等级修正。
    pub(crate) fn palm_hit(&mut self) -> Option<PalmHit> {
        self.profession.mage()?
            .melee
            .palm_hit(&self.runtime, &mut self.skill_environment.modifier)
    }
    /// 友军效果和对友攻击采用同一挥鞭实例。
    pub(crate) fn whip_effect(&self, monster: bool) -> Option<WhipEffect> {
        self.profession.mage()?
            .current_whip(&self.runtime)?
            .effect(&self.runtime, monster)
    }
    /// 只返回当前挥鞭的相应受体攻击副本。
    pub(crate) fn whip_friend_attack(&self, monster: bool) -> Option<&AttackInfo> {
        Some(
            self.profession.mage()?
                .current_whip(&self.runtime)?
                .attack(monster),
        )
    }
    /// 公共命中入口只借出已判定的接触、实际动作和物件集合。
    pub(crate) fn mage_melee_contact(
        &mut self,
        contact: crate::collision::CollisionBox,
        position: [i32; 3],
        target: Option<[u16; 2]>,
    ) -> Result<()> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(());
        };
        mage.onAttack_Mage(
            &mut self.runtime,
            &mut self.objects,
            self.skill_environment.modifier.ai.is_some(),
            contact,
            position,
            target,
        )
    }
}

impl Melee {
    /// 736B6A 首 DWORD 是零，重量起点和倍率之后才写主体与墙壁的百分比增量。
    fn palm_hit(&self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Option<PalmHit> {
        let Hand::Released { held } = self.hand? else {
            return None;
        };
        let p = self.palm.as_ref()?;
        let s = GetSkill(&r.skills, HAND_STRIKE)?;
        let mut data = vec![0; 23];
        let full = held >= self.limit;
        let rebound = if full {
            [GetIntData(s, 4, Some(m)), GetIntData(s, 3, Some(m)), 15]
        } else {
            [0, 0, -1]
        };
        for (word, value) in data[4..10].chunks_exact_mut(2).zip(rebound) {
            word.copy_from_slice(&(value as i16).to_le_bytes());
        }
        data[18..22].copy_from_slice(&100000i32.to_le_bytes());
        data[22] = 5;
        let attack = interpolate(
            GetAttackBonusRate(s, 5, Some(m)) - 100,
            GetAttackBonusRate(s, 6, Some(m)) - 100,
            held,
            self.limit,
        );
        data.extend_from_slice(&(attack as i16).to_le_bytes());
        if full {
            data.extend_from_slice(
                &((GetAttackBonusRate(s, 7, Some(m)) - 100) as i16).to_le_bytes(),
            );
        }
        Some(PalmHit {
            definition: p.body.clone(),
            wall: p.wall.clone(),
            data,
        })
    }
}

impl super::native::Mage {
    /// 736854、736CE7 仅在本体实际命中时生成独立图形或震屏，生命周期交由 ObjectWorld。
    #[allow(non_snake_case)]
    fn onAttack_Mage(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut crate::passive_object::ObjectWorld,
        ai: bool,
        contact: crate::collision::CollisionBox,
        position: [i32; 3],
        target: Option<[u16; 2]>,
    ) -> Result<()> {
        self.battle.contact(r, target, position, world)?;
        self.teana.contact(r, contact, position, world)?;
        if self.battle.exclusive() {
            return Ok(());
        }
        match GetState(&r.action).job::<MageState>() {
            Some(MageState::RandomPierceStrike) => self.pierce.contact(r),
            Some(MageState::Swing) => {
                let clip = &self.melee.whip.as_ref().context("missing Whip")?.hit;
                let [x, _, z] = contact.center();
                world.effects.push(clip.CreateDrawOnlyObject(
                    r.resources.now_ms,
                    [x, position[1], z],
                    position[0] < GetXPos(r),
                )?);
            }
            Some(MageState::HandStrike)
                if IsMyControlObject(r)
                    && !ai
                    && let Some(shake) = r.skills.skills[&HAND_STRIKE].shake_screen(-1) =>
            {
                world.outputs.push((
                    0,
                    r.position(),
                    GetDirection(&r.resources) == MovementDirection::Right,
                    crate::action::Command::Shake(shake),
                ));
            }
            _ => {}
        }
        Ok(())
    }
    /// 73954A 碎霸与鞭挞重用 Swing。攻击副本和受体效果必须使用同一动作判断。
    fn current_whip(&self, r: &CharacterRuntime) -> Option<&Whip> {
        if self.battle.exclusive()
            || GetState(&r.action).job::<MageState>() != Some(MageState::Swing)
        {
            return None;
        }
        self.melee.whip.as_ref()
    }
}

impl Whip {
    /// 5DA560 通过 5658E0 按施放等级读基础列，友方属性不套用伤害换算。
    fn effect(&self, r: &CharacterRuntime, monster: bool) -> Option<WhipEffect> {
        let s = GetSkill(&r.skills, WHIP_SKILL)?;
        let value = |i| GetLevelData(s, i, s.level, None);
        let col = if monster { 1 } else { 6 };
        let mut changes = vec![
            crate::global::status::CreateChangeStatus(stat::MOVE_SPEED, false, value(col) as f32),
            crate::global::status::CreateChangeStatus(stat::ATTACK_SPEED, false, value(col + 1) as f32),
        ];
        if monster {
            changes.extend([stat::STRENGTH, stat::INTELLIGENCE].map(|kind| {
                crate::global::status::CreateChangeStatus(kind, false, value(10 + kind) as f32)
            }));
        }
        Some(WhipEffect {
            duration: value(0),
            limit: GetIntData(s, i32::from(!monster), None).try_into().ok()?,
            changes,
            warlike: value(3),
            sight: value(4),
            chance: 1. + value(5) as f32 * 0.01,
            power: self.power.clone(),
        })
    }
    /// 73954A 按受体切换攻击副本，不重置挥鞭的命中历史。
    fn attack(&self, monster: bool) -> &AttackInfo {
        if monster {
            &self.monster
        } else {
            &self.character
        }
    }
}

#[cfg(test)]
#[path = "melee_test.rs"]
mod tests;
