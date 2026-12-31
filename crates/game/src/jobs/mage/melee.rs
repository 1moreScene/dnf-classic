//! 741CFF..7420FE 的鞭挞和落花掌。攻击表、蓄力附层和独立命中特效分别管理。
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
use super::{MageState, caster::Caster};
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
    effects.animations.push(EffectAnimation {
        variation: None,
        ground: false,
        alpha: None,
        layer: 1,
        path: path.into(),
        animation: EffectClip::load(a, path)?.start(now)?,
        attached: false,
        offset: [0; 2],
        scale: 1.,
    });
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
        if self.palm.is_none() && GetSkillLevel(&r.skills, 14) > 0 {
            r.resources.motions.load_extra(a, 4, now)?;
            caster.load_group(a, r, effects, 4)?;
            let body = crate::passive_object::ObjectDefinition::load(a, 23029)?;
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
        if self.whip.is_none() && GetSkillLevel(&r.skills, 20) > 0 {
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
        GetSkill(&r.skills, 14).filter(|s| s.level > 0)?;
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
                    vec![1, elapsed],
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
                20,
                CharacterState::for_job(MageState::Swing),
                &[20],
            )?
        {
            return Ok(true);
        }
        if (basic::ground_skill_allowed(c) || c.state.job::<MageState>() == Some(MageState::Thrust))
            && self.keys.matched(input, 14)?
        {
            return basic::request_matched_skill(input, queue, 14, state, &[0, 14]);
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
                ensure!(entry.arguments == [20], "invalid Whip arguments");
                let w = self.whip.as_ref().context("Whip not loaded")?;
                basic::begin_motion(r, 5, w.enemy)?;
                let s = GetSkill(&r.skills, 20)
                    .filter(|s| s.level > 0)
                    .context("Whip not learned")?;
                let a = &mut r.resources.motions.attack;
                let percent =
                    GetCurrentAttackBonusRate(a).wrapping_add(GetAttackBonusRate(s, 8, Some(m)));
                let fixed = GetPower(s, 9, Some(m));
                SetCurrentAttackBonusRate(a, percent.wrapping_sub(100));
                a.damage += fixed
                    .wrapping_mul(100)
                    .checked_div(percent)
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
                    r.skills.skills.get(&14).is_some_and(|s| s.level > 0),
                    "HandStrike not learned"
                );
                match entry.arguments.as_slice() {
                    [0, 14] => {
                        basic::begin_extra(r, 4, None)?;
                        let s = &r.skills.skills[&14];
                        let bonus = GetLevelData(s, 4, s.level, Some(m));
                        self.limit = GetIntData(s, 2, Some(m));
                        ensure!(self.limit > 0, "invalid HandStrike duration");
                        Self::stop(r, 2, (1. + f64::from(bonus) * f64::from(0.001_f32)) as f32)?;
                        basic::finish_motion(r, entry)?;
                        start(r, &mut effects.animations[p.layer])?;
                        self.hand = Some(Hand::Start);
                    }
                    [1, elapsed] if *elapsed >= 0 => {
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
                        let s = &r.skills.skills[&14];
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
                    caster.show_group(r, effects, 4, 0, [0, -106])?;
                    self.hand = Some(Hand::Charging {
                        start: elapsed,
                        full: false,
                    });
                }
                if let Some(Hand::Charging { start, full }) = self.hand {
                    if !full && elapsed.wrapping_sub(start) >= self.limit {
                        caster.show_group(r, effects, 4, 1, [0, -106])?;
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
        self.mage.as_ref().is_some_and(|m| m.melee.palm.is_some())
    }
    /// 736B6A 首 DWORD 是零，重量起点和倍率之后才写主体与墙壁的百分比增量。
    pub(crate) fn palm_hit(&mut self) -> Option<PalmHit> {
        let melee = &self.mage.as_ref()?.melee;
        let Hand::Released { held } = melee.hand? else {
            return None;
        };
        let p = melee.palm.as_ref()?;
        let s = GetSkill(&self.runtime.skills, 14)?;
        let m = &mut self.skill_environment.modifier;
        let mut data = vec![0; 23];
        let full = held >= melee.limit;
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
            melee.limit,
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
    /// 5DA560 通过 5658E0 按施放等级读基础列，友方属性不套用伤害换算。
    pub(crate) fn whip_effect(&self, monster: bool) -> Option<WhipEffect> {
        if self.mage.as_ref()?.battle.exclusive() {
            return None;
        }
        let w = self.mage.as_ref()?.melee.whip.as_ref()?;
        if GetState(&self.runtime.action).job::<MageState>() != Some(MageState::Swing) {
            return None;
        }
        let s = GetSkill(&self.runtime.skills, 20)?;
        let value = |i| GetLevelData(s, i, s.level, None);
        let col = if monster { 1 } else { 6 };
        let mut changes = vec![
            crate::global::status::CreateChangeStatus(11, false, value(col) as f32),
            crate::global::status::CreateChangeStatus(10, false, value(col + 1) as f32),
        ];
        if monster {
            changes.extend([0, 1].map(|kind| crate::global::status::CreateChangeStatus(
                kind,
                false,
                value(10 + kind) as f32,
            )));
        }
        Some(WhipEffect {
            duration: value(0),
            limit: GetIntData(s, i32::from(!monster), None).try_into().ok()?,
            changes,
            warlike: value(3),
            sight: value(4),
            chance: 1. + value(5) as f32 * 0.01,
            power: w.power.clone(),
        })
    }
    /// 73954A 按当前受体切换 ATK 副本，原始命中历史仍归同一次挥鞭。
    pub(crate) fn whip_friend_attack(&self, monster: bool) -> Option<&AttackInfo> {
        if self.mage.as_ref()?.battle.exclusive() {
            return None;
        }
        if GetState(&self.runtime.action).job::<MageState>() != Some(MageState::Swing) {
            return None;
        }
        let w = self.mage.as_ref()?.melee.whip.as_ref()?;
        Some(if monster { &w.monster } else { &w.character })
    }
    /// 736854、736CE7 仅在本体实际命中时生成独立图形或震屏，生命周期交由 ObjectWorld。
    pub(crate) fn mage_melee_contact(
        &mut self,
        contact: crate::collision::CollisionBox,
        position: [i32; 3],
        target: Option<[u16; 2]>,
    ) -> Result<()> {
        let Some(mage) = &mut self.mage else {
            return Ok(());
        };
        mage.battle
            .contact(&mut self.runtime, target, position, &mut self.objects)?;
        mage.teana
            .contact(&self.runtime, contact, position, &mut self.objects)?;
        if mage.battle.exclusive() {
            return Ok(());
        }
        let r = &self.runtime;
        match GetState(&r.action).job::<MageState>() {
            Some(MageState::RandomPierceStrike) => mage.pierce.contact(&mut self.runtime),
            Some(MageState::Swing) => {
                let clip = &mage.melee.whip.as_ref().context("missing Whip")?.hit;
                let [x, _, z] = contact.center();
                self.objects.effects.push(clip.CreateDrawOnlyObject(
                    r.resources.now_ms,
                    [x, position[1], z],
                    position[0] < GetXPos(r),
                )?);
            }
            Some(MageState::HandStrike)
                if IsMyControlObject(r)
                    && self.skill_environment.modifier.ai.is_none()
                    && let Some(shake) = r.skills.skills[&14].shake_screen(-1) =>
            {
                self.objects.outputs.push((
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::StateRequest;

    /// 747919、747A29 两个入口使用固定的武器动作槽。各武器与两种粉末均核对原 CPU 计算。
    #[test]
    fn mage_melee_weapons() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let evidence: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/pvf-script/evidence/mage-melee.json"
        )))?;
        let request = |state, arguments| StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        };
        let standing = || request(CharacterState::Standing, vec![]);
        let hand = CharacterState::for_job(MageState::HandStrike);
        let swing = CharacterState::for_job(MageState::Swing);
        for weapon in 0..5 {
            for (level, powder) in [(1, None), (5, Some(89)), (20, Some(90))] {
                let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], weapon, 0, 60, 1)?;
                p.install_skills(&a, &[[14, level], [20, level], [89, 1], [90, 1]])?;
                if level == 1 {
                    for row in evidence["weapon_costs"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|r| r["weapon"] == weapon)
                    {
                        let id = row["skill"].as_i64().unwrap() as i32;
                        let s = &p.runtime.skills.skills[&id];
                        let mut owner = p.skill_environment.owner();
                        assert_eq!(row["mp"], s.mp_cost(-1, Some(&mut owner))?);
                        assert_eq!(row["cool_time"], s.cool_time(-1, Some(&mut owner))?);
                    }
                }
                p.runtime.resources.attributes.attack_speed = 800 + weapon as i32 * 100;
                p.runtime.resources.attributes.jump_attack_speed = 1250;
                p.runtime.resources.attributes.cast_speed = 1500;
                if let Some(skill) = powder {
                    super::super::powder::finish_buff(
                        &mut p.runtime,
                        skill,
                        &mut p.skill_environment.modifier,
                    )?;
                }
                assert_eq!(
                    super::super::powder::kind(&p.runtime, p.weapon()),
                    powder.filter(|_| weapon == 4)
                );
                let attached = |p: &PlayerCharacter| {
                    p.effects
                        .animations
                        .iter()
                        .filter(|a| a.attached)
                        .map(|a| a.path.clone())
                        .collect::<Vec<_>>()
                };
                for row in evidence["palm"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|r| r["level"] == level)
                {
                    p.receive_state(&request(hand, vec![0, 14]))?;
                    assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 4);
                    if level == 1 {
                        assert_eq!(p.runtime.movement.animation_rate, 800 + weapon as i32 * 100);
                    }
                    assert_eq!(
                        attached(&p),
                        ["character/mage/effect/animation/handstrike.ani"]
                    );
                    let held = row["ms"].as_i64().unwrap() as i32;
                    p.receive_state(&request(hand, vec![1, held]))?;
                    let a = &p.runtime.resources.motions.attack;
                    assert!(a.weapon_damage_apply);
                    assert_eq!(a.attack_type, 0);
                    assert_eq!(row["bonus"], a.damage_bonus);
                    assert_eq!(row["damage"].as_f64().unwrap() as f32, a.damage);
                    assert_eq!(row["push"], a.push_aside);
                    assert_eq!(row["lift"], a.lift_up);
                    let data = p
                        .palm_hit()
                        .unwrap()
                        .data
                        .iter()
                        .map(|v| format!("{v:02x}"))
                        .collect::<String>();
                    assert_eq!(row["data"], data);
                    assert_eq!(
                        attached(&p),
                        ["character/mage/effect/animation/handstrike.ani"]
                    );
                    p.receive_state(&standing())?;
                }
                let row = evidence["whip"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["level"] == level)
                    .unwrap();
                p.receive_state(&request(swing, vec![20]))?;
                assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 5);
                assert_eq!(p.runtime.movement.animation_rate, 1250);
                assert_eq!(
                    attached(&p),
                    ["character/mage/effect/animation/whiptomonsterswing.ani"]
                );
                let a = &p.runtime.resources.motions.attack;
                assert!(a.weapon_damage_apply);
                assert_eq!(a.attack_type, 1);
                assert_eq!(row["bonus"], a.damage_bonus);
                assert_eq!(row["damage"].as_f64().unwrap() as f32, a.damage);
                assert_eq!(row["hit"], a.hit_integer);
                assert_eq!(p.whip_friend_attack(true).unwrap().damage, 1.);
                assert_eq!(p.whip_friend_attack(false).unwrap().damage, 0.);
                assert!(!p.whip_friend_attack(true).unwrap().weapon_damage_apply);
                assert!(!p.whip_friend_attack(false).unwrap().weapon_damage_apply);
                p.receive_state(&standing())?;
                assert!(attached(&p).is_empty());
            }
        }
        Ok(())
    }

    /// 实际快捷键和右、右、技能指令分别测试起手松键、满蓄仍保持，以及命中停顿扣时。
    #[test]
    fn mage_melee_charge_inputs() -> Result<()> {
        use crate::character::input::LogicalKey;
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let hand = CharacterState::for_job(MageState::HandStrike);
        for command in [false, true] {
            for early in [false, true] {
                let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 0)?;
                p.runtime.network_identity = Some([0x111, 7]);
                p.install_skills(&a, &[[14, 1]])?;
                let entries = &mut p.runtime.skill_input.entries;
                let slot = entries
                    .iter()
                    .position(|e| *e == Some(14))
                    .context("missing HandStrike binding")?;
                entries.swap(0, slot);
                let b = &p.skill_environment.bindings;
                let key = if command {
                    b.keys[&(LogicalKey::Skill as i32)].key
                } else {
                    b.shortcuts[0]
                };
                let right = b.keys[&(LogicalKey::Right as i32)].key;
                let mut dev = crate::input::BindingInputContext::default();
                let mut start = None;
                let mut released = false;
                for now in (10..=2000).step_by(10) {
                    dev.primary
                        .set_key(right, command && matches!(now, 10 | 30));
                    let release = if early {
                        60
                    } else {
                        start.map_or(2000, |t| t + 650)
                    };
                    dev.primary.set_key(key, now >= 50 && now < release);
                    let keys = p
                        .skill_environment
                        .bindings
                        .sample(&mut dev, &mut p.runtime, true);
                    p.update(now, &keys, None)?;
                    if let Some(q) = p.runtime.pending_request()
                        && q.state == hand
                        && q.arguments[0] == 1
                    {
                        if early {
                            assert!(q.arguments[1] < 500);
                        } else {
                            assert_eq!(q.arguments[1], 600);
                        }
                        released = true;
                    }
                    p.apply_local_notifications()?;
                    if now == 50 {
                        assert_eq!(p.runtime.action.state, hand, "command={command}");
                    }
                    if released {
                        assert_eq!(
                            p.palm_hit().unwrap().data.len(),
                            if early { 25 } else { 27 }
                        );
                        break;
                    }
                    if !early
                        && start.is_none()
                        && matches!(
                            p.mage.as_ref().unwrap().melee.hand,
                            Some(Hand::Charging { .. })
                        )
                    {
                        start = Some(now);
                        p.runtime.pause_for_hit(50)?;
                    }
                    if start.is_some_and(|t| now - t == 600) {
                        assert_eq!(p.skill_hold(14).unwrap().progress, 1.);
                    }
                }
                assert!(released, "command={command} early={early}");
            }
        }
        Ok(())
    }

    /// 同一份 05h 参数送入控制席和接收席，接收席不得因本机没有发动键而自行释放。
    #[test]
    fn mage_melee_handstrike() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let state = CharacterState::for_job(MageState::HandStrike);
        let req = |arguments| StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        };
        for (held, percent, fixed) in [
            (0, 200, 52),
            (250, 250, 64),
            (500, 300, 77),
            (1100, 300, 77),
        ] {
            let mut player = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 1)?;
            player.install_skills(&a, &[[14, 1]])?;
            player.runtime.controlling = false;
            player.receive_state(&req(vec![0, 14]))?;
            for now in (10..=950).step_by(10) {
                player.update(now, &Default::default(), None)?;
            }
            assert_eq!(
                player
                    .runtime
                    .resources
                    .motions
                    .motion_snapshot()
                    .unwrap()
                    .frame,
                7
            );
            assert!(player.runtime.pending_request().is_none());
            assert_eq!(player.skill_hold(14).unwrap().progress, 1.);
            player.receive_state(&req(vec![1, held]))?;
            let attack = &player.runtime.resources.motions.attack;
            assert_eq!(attack.damage_bonus, percent - 100);
            assert_eq!(attack.damage, fixed as f32 * 100. / percent as f32);
            assert_eq!((attack.push_aside, attack.lift_up), (400, 200));
            assert_eq!(
                player
                    .runtime
                    .resources
                    .motions
                    .motion_snapshot()
                    .unwrap()
                    .frame,
                8
            );
            assert!(!player.skill_hold(14).unwrap().active);
            player.receive_state(&StateRequest {
                state: CharacterState::Standing,
                arguments: vec![],
                priority: 0,
                sent: true,
            })?;
            assert!(!player.effects.animations.iter().any(|fx| fx.attached));
        }
        Ok(())
    }

    /// 鞭挞按目标选择三份原 ATK，独立命中特效在主体退出后由对象世界回收。
    #[test]
    fn mage_melee_whip() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 1)?;
        p.install_skills(&a, &[[20, 1]])?;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(MageState::Swing),
            arguments: vec![20],
            priority: 1,
            sent: true,
        })?;
        let attack = &p.runtime.resources.motions.attack;
        assert_eq!(
            (attack.damage, attack.damage_bonus, attack.attack_type),
            (20., 60, 1)
        );
        assert_eq!(p.whip_friend_attack(true).unwrap().damage, 1.);
        assert_eq!(p.whip_friend_attack(false).unwrap().damage, 0.);
        let hit = crate::collision::CollisionBox::from_bounds([330, 230, 50, 10, 10, 10]);
        p.mage_melee_contact(hit, [340, 230, 0], None)?;
        assert_eq!(p.objects.effects.len(), 1);
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(!p.effects.animations.iter().any(|fx| fx.attached));
        assert_eq!(p.objects.effects.len(), 1);
        for now in (10..=2000).step_by(10) {
            p.update(now, &Default::default(), None)?;
        }
        assert!(p.objects.effects.is_empty());
        Ok(())
    }

    /// 同队角色的两份加速与实际 PTL 共用存活期，解除后不再发射，场上余粒自行结束。
    #[test]
    fn mage_melee_whip_party_particles() -> Result<()> {
        use crate::combat::character_hit::HitCharacter;
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 0)?;
        let mut target = PlayerCharacter::load_job(&a, 0, [380., 230., 0.], 1, 0, 60, 0)?;
        p.install_skills(&a, &[[20, 1]])?;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(MageState::Swing),
            arguments: vec![20],
            priority: 1,
            sent: true,
        })?;
        let mut emitted = false;
        for now in (10..=4000).step_by(10) {
            target.update(now, &Default::default(), None)?;
            if matches!(now, 10 | 20 | 30) {
                p.friendly_contact(&mut target.runtime);
            }
            if now == 1000 {
                // DDC94C 的死亡回调不解除鞭挞，受体仍保持原来的两份独立期限。
                target.runtime.hp.dead = true;
                crate::jobs::common::advance(&mut target, &Default::default())?;
                target.runtime.hp.dead = false;
                assert_eq!(target.runtime.status_changes(now).count(), 0);
                let common = &mut target.runtime.common_skills;
                assert_eq!(common.timed_statuses(now).filter(|t| t.0 == 20).count(), 2);
                assert!(!common.active(20));
                common.disenchant();
                assert!(common.timed_statuses(now).all(|t| t.0 != 20));
            }
            target.advance_particles(&a)?;
            emitted |= !target.particles.particles.is_empty();
        }
        assert!(emitted);
        assert!(target.particles.particles.is_empty());
        Ok(())
    }
}
