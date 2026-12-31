//! CNFighter 的异常附加与挑衅。职业代码只负责选列、创建参数和目标，公共消费者持有计时与命中。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use crate::global::status::sendSetActiveStatusPacket;
use crate::{
    action::Kind,
    attack::AttackActiveStatus,
    character::{
        active_status::ActiveStatus,
        change_weapon_color::{CNChangeWeaponColor, WeaponColorPhase},
        damage::DamageRuntime,
        equipment_attack::StatusEnchantment,
        player_skill_environment::PlayerSkillEnvironment,
        skill_use::SkillUseState,
        mastery::PassiveDefense,
        movement::MovementDirection,
        runtime::CharacterRuntime,
    },
    passive_object::EffectClip,
    skill::{SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result};
use dnf_protocol::peer::SkillTargetPacket;
use dnf_pvf::{Archive, equipment::{ChangeStatus, ThrowItem}};
use crate::passive_object::ObjectWorld;
use super::Fighter;
#[path = "../double_throw/mod.rs"]
mod double_throw;
pub(in crate::jobs) use double_throw::DoubleThrow;
use std::{collections::BTreeSet, sync::Arc};

#[path = "../blood/mod.rs"]
mod blood;
#[cfg(test)]
#[path = "skills_test.rs"]
mod tests;
pub(in crate::jobs) use blood::Blood;
pub(super) use blood::BLOOD_OBJECT;

const OVERSTRAIN: i32 = 33;
pub(in crate::jobs) const POISON: i32 = 38;
pub const DOUBLE_THROW: i32 = 43;
pub(crate) const TAUNT: i32 = 44;
pub(super) const BUFFS: [i32; 3] = [POISON, DOUBLE_THROW, TAUNT];

/// 6D9240 的使用后判定。只在一次输入借用期间记录走火入魔，提交时消耗该记录。
#[derive(Default)]
pub(in crate::jobs) struct Overstrain(Option<i32>);

impl Overstrain {
    /// 6D925A 公共使用已成功。普通输入与 6D9BAE 蓄念炮共用这次职业检查。
    pub(in crate::jobs) fn after_use<'a>(
        &'a mut self,
        damage: &'a mut DamageRuntime,
    ) -> impl FnMut(&SkillCollection, i32, &mut PlayerSkillEnvironment) -> bool + 'a {
        move |skills, id, env| {
            self.0 = overstrain(skills, id, env, damage);
            self.0.is_none()
        }
    }

    /// 归还输入和伤害随机源的借用后发送自身眩晕。返回真时本次技能不能进入下一段。
    pub(in crate::jobs) fn finish(
        self,
        r: &mut CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<bool> {
        let Some(level) = self.0 else { return Ok(false) };
        stun(r, usage, env, level)?;
        Ok(true)
    }
}

/// 6D9240 先完成技能的公共使用，再只为念气类投一次千分数。命中分支不请求原动作。
fn overstrain(
    skills: &SkillCollection,
    id: i32,
    env: &mut PlayerSkillEnvironment,
    damage: &mut DamageRuntime,
) -> Option<i32> {
    let s = GetSkill(skills, OVERSTRAIN).filter(|s| s.level > 0)?;
    if !GetSkill(skills, id)?.isSkillClassType(crate::skill::CNRDSkill::NEN_SKILL_CLASS) {
        return None;
    }
    let chance = GetIntData(s, 0, Some(env));
    (((damage.random_value() % 1000) as i32) < chance).then(|| GetIntData(s, 1, Some(env)))
}

/// 6D92DD 经 +428 请求自身眩晕，随后经公共使用入口通知被动技能，观察端只消费 0E。
fn stun(
    r: &mut CharacterRuntime,
    usage: &mut SkillUseState,
    env: &mut PlayerSkillEnvironment,
    level: i32,
) -> Result<()> {
    let slot =
        ActiveStatus::Stun.parameters(&r.resources.statuses.table, level, r.queue.object_flags);
    let source = crate::character::active_status::ActiveStatusSource::character(r)?;
    sendSetActiveStatusPacket(r, &slot, source)?;
    usage.try_use_skill(
        OVERSTRAIN,
        GetSkill(&r.skills, OVERSTRAIN),
        crate::character::skill_use::SkillUseOptions::STANDARD,
        env,
    )?;
    Ok(())
}

/// 6DD3EA、6DD668 → 5CC2D0、5CC4A0。剧毒抵抗取角色修正，猛毒之血从职业表无所有者读取。
pub(crate) fn passive_defense(
    skills: &SkillCollection,
    modifier: &mut SkillModifierChain,
    defense: &mut PassiveDefense,
) {
    for id in [32, 65] {
        if let Some(s) = GetSkill(skills, id).filter(|s| s.level > 0) {
            let value = if id == 32 {
                GetIntData(s, 0, Some(modifier))
            } else {
                GetIntData(s, 0, None)
            };
            defense.resistances.push(("[poison resistance]", value));
        }
    }
}

/// 6F9937..6F9996 的 562760 末参为十三，用有符号乘法和整除保留小额伤害的截断。
pub(crate) fn poison_damage(
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
    damage: i32,
) -> i32 {
    let Some(mastery) = GetSkill(&r.skills, 65).filter(|s| s.level > 0) else {
        return damage;
    };
    damage.wrapping_add(damage.wrapping_mul(GetAttackBonusRate(mastery, 5, Some(modifier))) / 100)
}

/// 6F98AB..6F9A68。整次涂毒只有一个附加，强度在成功时结算，后续换武器只重建着色层。
pub(in crate::jobs) fn enchant(
    r: &mut CharacterRuntime,
    modifier: &mut SkillModifierChain,
    order: u64,
    duration: i32,
) {
    let s = &r.skills.skills[&POISON];
    let mut col = |i| GetLevelData(s, i, s.level, Some(modifier));
    let [probability, level, period, damage] = [1, 2, 3, 4].map(&mut col);
    let status = AttackActiveStatus {
        status: ActiveStatus::Poison as i32,
        probability: crate::numeric::truncate_i32(f64::from(probability) * f64::from(0.1f32))
            as f32,
        level,
        duration: period,
        parameters: vec![poison_damage(r, modifier, damage)],
    };
    let res = &mut r.resources;
    let start = res.now_ms;
    res.status_enchantment = Some(StatusEnchantment {
        skill: POISON,
        order,
        start,
        duration,
        status,
    });
    // 5B7400 按五百毫秒半周期在透明度五十和一百七十之间往返。
    let phase = WeaponColorPhase {
        effect: 0,
        blend: true,
        colors: [0x32bc197d, 0xaabc197d],
        duration: 500,
        triangle: true,
    };
    res.weapon_colors.retain(|c| c.skill != POISON);
    res.weapon_colors.push(CNChangeWeaponColor {
        skill: POISON,
        start,
        duration,
        weapon_types: vec![],
        alpha_only: false,
        first: phase,
        second: phase,
        change_at: -1,
    });
    res.play("BUFF_POISON_SPREAD");
}

pub(in crate::jobs) struct Provocation {
    waves: Vec<EffectClip>,
    marker: Arc<EffectClip>,
}

impl Provocation {
    /// 6F90E5 按一至三创建独立波纹，5CD367 另载目标头顶的动画。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        let waves = [
            "character/fighter/effect/animation/provocation1.ani",
            "character/fighter/effect/animation/provocation2.ani",
            "character/fighter/effect/animation/provocation3.ani",
        ]
        .into_iter()
        .map(|path| EffectClip::load(pvf, path))
        .collect::<Result<_>>()?;
        Ok(Self {
            waves,
            marker: Arc::new(EffectClip::load(
                pvf,
                "character/fighter/effect/animation/provocationed.ani",
            )?),
        })
    }
}

pub(crate) struct Taunt {
    pub source: [u16; 2],
    pub targets: Vec<[u16; 2]>,
    pub start: i32,
    pub duration: i32,
    pub penalty: ChangeStatus,
    pub resistance: ChangeStatus,
    pub resistance_duration: i32,
    pub marker: Arc<EffectClip>,
}

impl Taunt {
    // 6E2B53…6E2B78 → D468BC +50 → 578F40，FD63D8[8] 限制同类附加为一份。
    pub(crate) const CATEGORY: i32 = 8;
    pub(crate) const ICON: i32 = 0x17;

    /// 5CD190 直接投影角色的失误率，挑衅图形和 +54 图标独立。5CD585 只作用于怪物。
    pub(crate) fn apply_character(&self, r: &mut CharacterRuntime, world: &mut ObjectWorld) -> Result<()> {
        r.common_skills.replace_foreign(
            Self::CATEGORY,
            TAUNT,
            self.start,
            self.duration,
            vec![self.penalty.clone()],
        );
        r.common_skills
            .show_timed_icon(TAUNT, Self::ICON, self.start, r.height)?;
        r.resources.play(crate::jobs::common::ICON_SOUND);
        world.effects.push(self.marker.AddDrawOnlyAniFromParent(
            self.start,
            r.position(),
            [0, 0, r.height + 30],
            true,
        )?);
        Ok(())
    }
}

impl Fighter {
    /// 6F9057..6F9202 只有控制者按半径选敌，双方均按施放时的直径播放独立图形。
    pub(super) fn begin_taunt(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let skill = GetSkill(&r.skills, TAUNT).context("missing Provocation")?;
        let diameter = GetLevelData(skill, 1, skill.level, Some(m));
        let visuals = &self.provocation;
        let now = r.resources.now_ms;
        for clip in &visuals.waves {
            let mut wave = clip.CreateDrawOnlyObject(
                now,
                r.position(),
                GetDirection(&r.resources) == MovementDirection::Right,
            )?;
            wave.scale = diameter as f32 * f32::from_bits(0x3af74e40);
            world.effects.push(wave);
        }
        let Some(source) = r.network_identity else {
            return Ok(());
        };
        let mut effect = Taunt {
            source,
            targets: Vec::new(),
            start: now,
            duration: GetLevelData(skill, 0, skill.level, Some(m)),
            penalty: crate::global::status::CreateChangeStatus(
                33,
                false,
                GetLevelData(skill, 2, skill.level, Some(m)) as f32 * 0.1,
            ),
            resistance: crate::global::status::CreateChangeStatus(
                26,
                false,
                -GetLevelData(skill, 8, skill.level, None) as f32,
            ),
            resistance_duration: GetLevelData(skill, 0, skill.level, None),
            marker: visuals.marker.clone(),
        };
        if IsMyControlObject(r) {
            effect.targets = world.collect_area(
                source,
                r.position(),
                diameter / 2,
                false,
                |candidate, ally| {
                    if ally { None } else { candidate.network }
                },
            );
            r.common_skills.area_packet = Some(SkillTargetPacket {
                identity: source,
                skill: TAUNT as u8,
                targets: effect.targets.clone(),
            });
            r.common_skills.taunt = Some(effect);
        } else {
            self.pending_taunt = Some(effect);
        }
        Ok(())
    }

    /// 4EA520 按双标识消费一次原目标表。拒绝重复、同队及物件，已注销目标不恢复也不重新圈选。
    pub(super) fn receive_taunt(
        &mut self,
        r: &mut CharacterRuntime,
        world: &ObjectWorld,
        packet: SkillTargetPacket,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.network_identity != Some(packet.identity)
            || self.pending_taunt
                .as_ref()
                .is_none_or(|t| t.source != packet.identity)
        {
            return Ok(false);
        }
        let scene = world.action_scene();
        let team = scene
            .iter()
            .find(|c| c.network == Some(packet.identity))
            .and_then(|c| c.team);
        let mut seen = BTreeSet::new();
        let mut targets = vec![];
        for target in packet.targets {
            if !seen.insert(target) || target == packet.identity {
                return Ok(false);
            }
            let Some(other) = scene.iter().find(|c| c.network == Some(target)) else {
                continue;
            };
            if matches!(other.kind, Kind::Passive(_)) || team.is_some() && other.team == team {
                return Ok(false);
            }
            if other.alive {
                targets.push(target);
            }
        }
        let mut effect = self.pending_taunt.take().unwrap();
        effect.targets = targets;
        effect.start = r.resources.now_ms;
        r.common_skills.taunt = Some(effect);
        Ok(true)
    }
}
