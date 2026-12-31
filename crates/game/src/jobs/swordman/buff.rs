//! CNSwordman 的施法语音、等级列与附加效果。施法中断、重放、图标和寿命沿用公共状态 14。
use dnf_pvf::equipment::change_status as stat;
use crate::character::casting::args::{CASTING};
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::FAST_EQUIP;
use crate::jobs::constants::swordman::DURABILITY_UP;
use crate::jobs::constants::swordman::SENSE_VIOLENT_TEMPER;
use crate::jobs::constants::swordman::DEFENSE_DOWN_ON_CRITICAL;

use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::{
    character::{
        player_skill_environment::PlayerSkillEnvironment, runtime_resources::CharacterResources,
    },
    jobs::common::TimedEffect,
    skill::CNRDSkill,
};
use anyhow::Result;
use crate::character::equipment_effects::{AuraActor, AuraChanges, CNRDAuraModule};

/// 792700 先封印解除后武器奥义，目标由各自 SKL 静态列和角色修正链提供。
pub(in crate::jobs) fn apply_mastery(
    skills: &mut crate::skill::SkillCollection,
    modifier: &mut crate::skill::SkillModifierChain,
) {
    for source in [skill_id::GHOST_POWER_UP, skill_id::WEAPON_MASTERY] {
        skills.apply_passive_bonus(source, modifier);
    }
}

/// 791E70 → 7A27C0。恐惧光环的扫描记录由施法者持有，不借用脚下的被动对象。
#[derive(Default)]
pub(crate) struct DarkAura(Option<CNRDAuraModule>);

impl DarkAura {
    /// 5C20E0 选择敌对存活对象，5C2440 把暗抗和攻速写进同一个类别 41h。
    pub(crate) fn advance(
        &mut self,
        skill: Option<&CNRDSkill>,
        env: &mut PlayerSkillEnvironment,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        let Some(s) = skill.filter(|s| s.level > 0 && !owner.excluded) else {
            self.0 = None;
            return;
        };
        // 791F0F..791F20 有符号整除二，5C21E0 写入 577E00 比较的半径。
        let radius = GetIntData(s, 0, Some(env)) / 2;
        let dark = crate::global::status::CreateChangeStatus(
            stat::DARK_RESISTANCE,
            false,
            -GetLevelData(s, 0, s.level, Some(env)) as f32,
        );
        let speed = crate::global::status::CreateChangeStatus(
            stat::ATTACK_SPEED,
            true,
            -GetLevelData(s, 1, s.level, Some(env)) as f32 * 0.1,
        );
        let module = self.0.get_or_insert_with(|| CNRDAuraModule::new(
            dnf_pvf::equipment::ItemAura { radius, change: dark.clone() }, None, None,
        ));
        module.aura.radius = radius;
        module.aura.change = dark.clone();
        let source = crate::character::equipment_effects::AuraSource { actor: owner.identity, object: None };
        let scanned = module.scan_field(now, 250, owner, actors, true, 0x41, source, changes);
        if !scanned {
            return;
        }
        for &target in &module.members {
            // 5C2422 比较新值和旧值的绝对值。新值大于等于旧值时 +18 返回真。
            changes.maintain_pair(source, target, 0x41, scanned,
                |old| dark.value.abs() >= old.abs(), |_| [dark.clone(), speed.clone()]);
        }
    }
}

pub(crate) use crate::jobs::constants::swordman::DOT_AREA;
pub(crate) use crate::jobs::constants::swordman::AUTO_GUARD;
pub(crate) use crate::jobs::constants::swordman::RECKLESS;
pub(super) use crate::jobs::constants::swordman::OVERDRIVE;

/// 783F90 极鬼剑术（斩铁式）。同类上限来自静态列零，防御变化按触发时的生效等级保存。
pub(crate) fn critical(
    skills: &crate::skill::SkillCollection,
    env: &mut PlayerSkillEnvironment,
) -> Option<crate::jobs::SkillStatusChange> {
    let s = GetSkill(skills, DEFENSE_DOWN_ON_CRITICAL).filter(|s| s.level > 0)?;
    Some(crate::jobs::SkillStatusChange {
        kind: 0x42,
        duration: GetIntData(s, 1, Some(env)),
        change: crate::global::status::CreateChangeStatus(
            stat::PHYSICAL_DEFENSE,
            false,
            GetLevelData(s, 0, s.level, Some(env)).wrapping_neg() as f32,
        ),
        limit: GetIntData(s, 0, Some(env)),
        dispellable: true,
    })
}

#[cfg(test)]
#[path = "buff/buff_test.rs"]
mod tests;

/// 78C554 和 78DE3D 分开检查输入，接收端同样限定职业与已接入技能。
pub(crate) fn accepts(id: i32) -> bool {
    matches!(id, AUTO_GUARD | OVERDRIVE | RECKLESS | DOT_AREA)
}

/// 79F9FC 按当前施法技能选取语音。自动格挡在成功挂接时才播放效果音。
pub(crate) fn start(id: i32, resources: &mut CharacterResources) {
    if id == DOT_AREA {
        resources.play("SM_KILL_WAVE");
    } else if id == RECKLESS {
        resources.play("SM_CONGESTION");
    } else if id == OVERDRIVE {
        resources.play("SM_OVERDRIVE");
    }
}

/// 792110 在回到站立时按实际等级取值。破极兵刃的两个能力共用一个期限和图标槽。
pub(crate) fn finish(
    skill: &CNRDSkill,
    env: &mut PlayerSkillEnvironment,
    effect: &mut TimedEffect,
    resources: &mut CharacterResources,
) -> Result<()> {
    let mut value = |column| GetLevelData(skill, column, skill.level, Some(env));
    match skill.index {
        AUTO_GUARD => {
            // 4725C2 的 D1FDAC +40 为空，7924CB 挂接也未设置死亡注销位 +6C。
            effect.clear_on_death = false;
            effect.duration = value(1);
            effect.icon = 48;
            resources.play("AUTO_GUARD");
        }
        // 792347、5C8AE0、5C8A10。装备防御按百分数减少，速度由公共投影按千分值处理。
        RECKLESS => {
            // 79235B 与血气分流共用 36h 分类，DEA50C +40 为空。
            effect.category = 0x36;
            effect.clear_on_death = false;
            effect.duration = value(0);
            effect.icon = 12;
            for (kind, percent, amount) in [
                (stat::STRENGTH, false, value(1)),
                (stat::PHYSICAL_DEFENSE, true, -value(2)),
                (stat::MAGICAL_DEFENSE, true, -value(3)),
                (stat::INTELLIGENCE, false, -value(4)),
                (stat::MOVE_SPEED, false, value(5)),
                (stat::ATTACK_SPEED, false, value(6)),
            ] {
                effect.changes.push(crate::global::status::CreateChangeStatus(
                    kind,
                    percent,
                    amount as f32,
                ));
            }
            effect.changes.push(crate::global::status::CreateChangeStatus(
                stat::ALL_ACTIVE_STATUS_RESISTANCE,
                false,
                value(7) as f32,
            ));
            resources.play("BUFF_CONGESTION");
        }
        OVERDRIVE => {
            effect.duration = value(0);
            effect.changes = vec![
                crate::global::status::CreateChangeStatus(
                    stat::PHYSICAL_ATTACK,
                    false,
                    value(2) as f32,
                ),
                crate::global::status::CreateChangeStatus(
                    stat::PHYSICAL_CRITICAL,
                    false,
                    value(3) as f32 * 0.1,
                ),
            ];
            effect.icon = 7;
            effect.register_skill(0);
            effect.weapon_wear_percent = Some(value(1));
            resources.play("BUFF_OVERDRIVE");
        }
        _ => anyhow::bail!("unknown swordman buff"),
    }
    Ok(())
}

/// 791C61 按当前有效技能等级重写 +3B74，未学习时撤销原有数值。
pub(crate) fn refresh_wear(
    r: &mut crate::character::runtime::CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
) {
    r.skills.initialize_passive(skill_id::DARK_FRIENDSHIP, &mut env.modifier);
    r.resources.statuses.wear.weapon_reduction = GetSkill(&r.skills, DURABILITY_UP)
        .filter(|s| s.level > 0)
        .map_or(0, |s| GetLevelData(s, 0, s.level, Some(env)));
    // 791DE6、791E53。技能 55 的第三项只写 +3BF4。
    r.resources.statuses.wear.armor_reduction = GetSkill(&r.skills, SENSE_VIOLENT_TEMPER)
        .filter(|s| s.level > 0)
        .map_or(0, |s| GetIntData(s, 2, Some(env)));
}

/// 791B6C、791CC0、791F76 随有效等级重建的常驻附加能力，换装和决斗场共用。
pub(crate) fn passive_defense(
    skills: &crate::skill::SkillCollection,
    modifier: &mut crate::skill::SkillModifierChain,
) -> crate::character::mastery::PassiveDefense {
    let mut defense = crate::character::mastery::PassiveDefense::default();
    let learned = |id| GetSkill(skills, id).filter(|s| s.level > 0);
    if let Some(&[dark, light, ..]) = skills.passive_values(skill_id::DARK_FRIENDSHIP) {
        defense.resistances.extend([
            ("[dark resistance]", dark),
            ("[light resistance]", light),
        ]);
    }
    if let Some(s) = learned(SENSE_VIOLENT_TEMPER) {
        defense
            .resistances
            .push(("[blind resistance]", GetIntData(s, 0, Some(modifier))));
        defense.back_stuck = GetIntData(s, 1, Some(modifier)) as f32 * 0.1;
    }
    if let Some(s) = learned(skill_id::STUCK_UP_ON_COUNTER) {
        // 791FF4 先保存单精度百分数，7A0C8E 再乘十并截断成 +150 点数。
        let percent = GetLevelData(s, 0, s.level, Some(modifier)) as f32 * 0.1;
        defense.counter_stuck = crate::numeric::truncate_i32(f64::from(percent) * 10.);
    }
    defense
}

/// 77D3C0 疾影手只修改武器的穿脱冷却，等级和倍率来自当前装备环境。
pub(in crate::jobs) fn equipment_cool_time(r:&crate::character::runtime::CharacterRuntime,env:&mut PlayerSkillEnvironment,equipment:&dnf_pvf::equipment::Equipment,duration:i32)->i32 {
    if equipment.slot==9 && let Some(skill)=GetSkill(&r.skills,FAST_EQUIP) && skill.level>0 {
        duration.wrapping_mul(GetLevelData(skill,0,skill.level,Some(env)))/100
    } else { duration }
}

/// 77DA70 每个满足装备条件的部位各赠送一次波动刻印，在磨损前使用同一物件时间。
pub(in crate::jobs) fn equipment_skill_use(r:&mut crate::character::runtime::CharacterRuntime,modifier:&mut crate::skill::SkillModifierChain,index:i32)->Result<()> {
    use crate::character::equipment_effects::attack::SkillUseEffect;
    for i in 0..modifier.slots.len() {
        if let Some(SkillUseEffect::WaveMark)=modifier.slots[i].skill_use_effect(index) {
            let now=r.resources.now_ms;
            super::techniques::asura::grant_mark(r,modifier,now)?;
        }
    }
    Ok(())
}

/// 4E9DCB 暗天波动眼期间三种波动剑按觉醒列取值，其余由血之狂暴判定。
pub(in crate::jobs) fn cool_time(r:&crate::character::runtime::CharacterRuntime,env:&mut PlayerSkillEnvironment,id:i32,level:i32)->Result<Option<i32>> {
    if r.common_skills.active(skill_id::WAVE_EYE) && matches!(id, skill_id::NORMAL_WAVE | skill_id::ICE_WAVE | skill_id::FIRE_WAVE) {
        Ok(super::techniques::wave_eye::cool_time(r,env,id))
    } else { super::techniques::berserker::cool_time(r,env,id,level) }
}

/// 4EA190 加入杀意波动或释放刻印前，先按旧开关列表结算维持消耗。
pub(in crate::jobs) fn flush_before_entry(
    r: &crate::character::runtime::CharacterRuntime, request: &crate::character::StateRequest,
) -> bool {
    use crate::character::state::CharacterState;
    request.state == CharacterState::Standing && r.common_skills.preparing_skill() == Some(DOT_AREA)
        || request.state == CharacterState::Casting && request.arguments == [CASTING]
            && r.casting.is_some_and(|c| c.skill == super::techniques::asura::WAVE_MARK)
}
