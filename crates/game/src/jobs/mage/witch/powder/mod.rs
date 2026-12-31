//! 737410、7342B0、72E130。粉末附加对象、武器着色和各动作的三层图像共用原生命周期。
use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::mage as skill_id;
use crate::jobs::mage::MageState;
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager};
use crate::global::animation::{GetCurrentFrameIndex, ProcAnimation, Rewind};
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttackBonusRate, setAttackInfoType};
use crate::global::object::{GetDirection, GetState};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::{
    attack::AttackInfo,
    character::{change_weapon_color::{CNChangeWeaponColor,WeaponColorPhase},runtime::CharacterRuntime,
        state::CharacterState,weapon::{MageWeapon,WeaponSubType}},
    jobs::player::{EffectAnimation,PlayerEffects},
    passive_object::{EffectClip,ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context,Result};
use dnf_pvf::Archive;
use std::{collections::BTreeMap,ops::Range};

/// 72C2B0 同时检查附加对象有效位和当前武器子类型，武器颜色无效时不能仍改变攻击。
pub(super) fn kind(r:&CharacterRuntime,weapon:WeaponSubType)->Option<i32> {
    if weapon!=WeaponSubType::Mage(MageWeapon::Broom) {return None;}
    r.resources.weapon_colors.iter().rev().find(|c|matches!(c.skill, skill_id::CHILLING_POWDER
        | skill_id::DEATH_POWDER) && c.active(r.resources.now_ms)).map(|c|c.skill)
}

/// 7342B0 添加已归一的固定伤害，保留原武器伤害开关；三槽异常只使用首个空槽。
pub(super) fn apply_attack(
    info: &mut AttackInfo,
    skill: &crate::skill::CNRDSkill,
    state: CharacterState,
    index: i32,
    modifier: &mut SkillModifierChain,
) -> Result<()> {
    let column = match state {
        CharacterState::NormalAttack => index + 1,
        CharacterState::JumpAttack => index + 4,
        CharacterState::DashAttack => 6,
        s if s.job::<MageState>() == Some(MageState::UpperSwing) => 7,
        s if s.job::<MageState>() == Some(MageState::Thrust) => 8,
        _ => 1,
    };
    let fixed = GetPower(skill, column, Some(modifier));
    let base = GetCurrentAttackBonusRate(info).wrapping_add(100);
    let normalized = crate::skill::normalized_power(base, fixed)
        .context("invalid powder damage ratio")?;
    setAttackInfoType(info, 1);
    info.elemental_properties
        .insert(if skill.index == skill_id::CHILLING_POWDER { 1 } else { 2 });
    info.damage += normalized as f32;
    SetCurrentAttackBonusRate(
        info,
        GetIntData(skill, 0, Some(modifier)).wrapping_mul(base) / 100 - 100,
    );
    let rate = GetLevelData(skill, 9, skill.level, Some(modifier)) as f32 * 0.01_f32 + 1.;
    let scaled = (f64::from(GetAttackInfoHitDelayRateDamager(info)) * f64::from(rate)) as f32;
    SetAttackInfoHitDelayRateDamager(info, (f64::from(scaled) / f64::from(0.7_f32)) as f32);
    if let Some(status) = info.first_empty_status() {
        status.status = if skill.index == skill_id::CHILLING_POWDER {
            ActiveStatus::Freeze
        } else {
            ActiveStatus::Poison
        } as i32;
        status.probability = GetLevelData(skill, 10, skill.level, Some(modifier)) as f32 * 0.1_f32;
        status.level = GetLevelData(skill, 11, skill.level, Some(modifier));
        status.duration = GetLevelData(skill, 12, skill.level, Some(modifier));
        if skill.index == skill_id::DEATH_POWDER {
            status
                .parameters
                .push(GetLevelData(skill, 13, skill.level, Some(modifier)));
        }
    }
    Ok(())
}

/// 737F49 只在状态十四正常切回站立后启动同一附加对象；友好技能修正仍取原第三列。
pub(in crate::jobs) fn finish_buff(
    r: &mut CharacterRuntime,
    skill: i32,
    modifier: &mut SkillModifierChain,
) -> Result<()> {
    let s = GetSkill(&r.skills, skill).context("powder skill missing")?;
    let mut duration = GetLevelData(s, 0, s.level, Some(modifier));
    let friendly = if skill == skill_id::CHILLING_POWDER { skill_id::FRIENDLY_JACK_FROST } else { skill_id::FRIENDLY_BLACK_CAT };
    if let Some(s) = GetSkill(&r.skills, friendly).filter(|s| s.level > 0) {
        duration += GetLevelData(s, 3, s.level, Some(modifier));
    }
    let (effect, color, end) = if skill == skill_id::CHILLING_POWDER {
        (2, 0xffff0000, 0x00ff0000)
    } else {
        (0, 0xaabc197d, 0x32bc197d)
    };
    // 737EF9 两种粉末复用 +3450，73813B 不传头顶图，73813D 允许驱散。
    // DDD05C 的 +50 直达 578F40，武器着色和攻击修正共用寿命，没有 CNChangeStatus 行。
    r.common_skills.remove_effect(if skill == skill_id::CHILLING_POWDER { skill_id::DEATH_POWDER } else { skill_id::CHILLING_POWDER });
    r.common_skills.timed_projection(skill, r.resources.now_ms, duration, vec![]).dispellable = true;
    r.resources.weapon_colors.retain(|c|!matches!(c.skill, skill_id::CHILLING_POWDER | skill_id::DEATH_POWDER));
    r.resources.weapon_colors.push(CNChangeWeaponColor {skill,start:r.resources.now_ms,duration,
        weapon_types:vec![4],alpha_only:false,change_at:duration-4500,
        first:WeaponColorPhase {effect,blend:true,colors:[color,u32::MAX],duration:0,triangle:true},
        second:WeaponColorPhase {effect,blend:true,colors:[color,end],duration:500,triangle:true}});
    Ok(())
}

#[derive(Default)]
pub(super) struct Powder {
    layers:BTreeMap<(i32,i32,i32),Range<usize>>,
    casts:BTreeMap<i32,Vec<EffectClip>>,
    emitted:bool,
}
impl Powder {
    /// 72E130 按动作段号和层号载入原三层，不按贴图名称复制对象或攻击框。
    pub fn load(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        for (skill, folder, casts) in [
            (
                skill_id::CHILLING_POWDER,
                "chillingpowder",
                &["character/mage/effect/animation/chillingpowder/cast.ani"][..],
            ),
            (
                skill_id::DEATH_POWDER,
                "deathpowder",
                &[
                    "character/mage/effect/animation/deathpowder/cast1.ani",
                    "character/mage/effect/animation/deathpowder/cast2.ani",
                ][..],
            ),
        ] {
            if GetSkillLevel(&r.skills, skill) <= 0 || self.casts.contains_key(&skill) {
                continue;
            }
            self.casts.insert(
                skill,
                casts
                    .iter()
                    .map(|p| EffectClip::load(a, p))
                    .collect::<Result<_>>()?,
            );
            for (state, action, count) in [
                (CharacterState::NormalAttack, "attack", 3),
                (CharacterState::JumpAttack, "jumpattack", 2),
                (CharacterState::DashAttack, "dashattack", 1),
                (CharacterState::for_job(MageState::UpperSwing), "upperswing", 1),
                (CharacterState::for_job(MageState::Thrust), "thrust", 1),
            ] {
                for index in 0..count {
                    let start=effects.animations.len();
                    for layer in 1..=3 {
                        let name = if count > 1 {
                            format!("{action}{}-{layer}", index + 1)
                        } else {
                            format!("{action}{layer}")
                        };
                        let path = format!("character/mage/effect/animation/{folder}/{name}.ani");
                        let effect = EffectAnimation::load(a, path, layer, r.resources.now_ms)?;
                        effects.animations.push(effect);
                    }
                    self.layers.insert((skill,state.native_code(),index),start..effects.animations.len());
                }
            }
        }
        Ok(())
    }
    /// 74D3D9 等动作在基础 ATK 安装完成后调用公共粉末变更器，再按原层顺序挂接。
    pub fn enter_attack(&mut self,r:&mut CharacterRuntime,weapon:WeaponSubType,modifier:&mut SkillModifierChain,effects:&mut PlayerEffects)->Result<()> {
        for range in self.layers.values() {for effect in &mut effects.animations[range.clone()] {effect.attached=false;}}
        let Some(skill)=kind(r,weapon) else {return Ok(())};
        let state = GetState(&r.action);
        let index = match state {
            CharacterState::JumpAttack | CharacterState::NormalAttack => r.action.getAttackIndex(),
            CharacterState::DashAttack => 0,
            s if matches!(s.job::<MageState>(), Some(MageState::UpperSwing | MageState::Thrust)) => 0,
            _ => return Ok(()),
        };
        // 74D4AD 的龙花霸第二段直接跳往 7536D1，不经过 7342B0。
        if super::battle_mage::teana::active(r)
            || state == CharacterState::NormalAttack && index == 1 && super::finish_attack_enabled(r)
        {
            return Ok(());
        }
        let s = GetSkill(&r.skills, skill).context("powder skill missing")?;
        apply_attack(&mut r.resources.motions.attack, s, state, index, modifier)?;
        let range = self
            .layers
            .get(&(skill, state.native_code(), index))
            .context("missing powder layers")?;
        for effect in &mut effects.animations[range.clone()] {
            Rewind(&mut effect.animation, r.resources.now_ms)?;
            effect.animation.set_speed(r.resources.animation_percent)?;
            ProcAnimation(&mut effect.animation, r.resources.now_ms)?;
            effect.attached=true;
        }
        Ok(())
    }
    /// 743170 状态十四只重置一次性帧门并播放所属粉末语音。
    pub fn begin(&mut self,r:&mut CharacterRuntime,skill:i32) {self.emitted=false;r.resources.play(if skill==skill_id::CHILLING_POWDER {"WZ_CHILLING_POWDER"}else{"WZ_DEATH_POWDER"});}
    /// 73B9xx 主体超过第一帧才生成独立施放对象，角色转向不会回写已有对象方向。
    pub fn advance(&mut self,r:&CharacterRuntime,skill:Option<i32>,world:&mut ObjectWorld)->Result<()> {
        if GetState(&r.action)!=CharacterState::Buff || self.emitted || !r.resources.motions.motion_snapshot().is_some_and(|m|GetCurrentFrameIndex(&m)>1) {return Ok(())};
        let Some(clips)=skill.and_then(|s|self.casts.get(&s)) else {return Ok(())};
        self.emitted=true;
        for clip in clips {world.effects.push(clip.CreatePooledObject(r.resources.now_ms,r.position(),GetDirection(&r.resources)==crate::character::movement::MovementDirection::Right)?);}
        Ok(())
    }
}
