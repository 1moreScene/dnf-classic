//! 6EC9B0 与 6F8F10 的 CNFighter 状态十四成功回调，临时装备与附加属性分别沿公共消费者。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::fighter::PHYSICAL_DEFENSE_UP;

use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::{
    character::{
        player_skill_environment::PlayerSkillEnvironment, runtime_resources::CharacterResources,
    },
    jobs::common::TimedEffect,
    skill::CNRDSkill,
};
use anyhow::Result;
use super::Fighter;
use crate::{
    character::runtime::CharacterRuntime, jobs::player::PlayerEffects,
    particle_scene::ParticleScene, passive_object::ObjectWorld, skill::SkillModifierChain,
};

/// 6F8F10 中不登记普通 TimedEffect 的两个出口。
pub(in crate::jobs) fn immediate(id: i32) -> bool {
    matches!(id, SUPER_ARMOR | super::brawler::TAUNT)
}

/// 原附加登记前按该次顺序和期限安装涂毒，随后才可投影图标。
pub(in crate::jobs) fn before_registration(
    id: i32,
    r: &mut CharacterRuntime,
    modifier: &mut SkillModifierChain,
    effect: &TimedEffect,
) {
    if id == super::brawler::POISON {
        super::brawler::enchant(r, modifier, effect.order, effect.duration);
    }
}

impl Fighter {
    /// 同步完成霸体附加或挑衅选敌，失去技能时不播放成功声音、也不补发目标表。
    pub(in crate::jobs) fn finish_immediate(
        &mut self,
        id: i32,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        let Some(skill) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
            return Ok(());
        };
        if id == SUPER_ARMOR {
            finish_armor(skill, env, &mut r.common_skills.super_armor, &mut r.resources)?;
            let now = r.resources.now_ms;
            crate::character::super_armor::SuperArmorAppendages::flush(r, effects, particles, now)?;
            armor_sounds(&mut r.resources);
            return Ok(());
        }
        self.begin_taunt(r, &mut env.modifier, world)
    }

    /// 945CFC 按本次消息编号选择施放方对应的唯一目标表，未确认的名单不能跨房间。
    pub(in crate::jobs) fn receive_targets(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        world: &ObjectWorld,
        packet: dnf_protocol::peer::SkillTargetPacket,
    ) -> Result<bool> {
        match i32::from(packet.skill) {
            super::brawler::TAUNT => self.receive_taunt(r, world, packet),
            super::nen_aura::WHITE_TIGER => self.receive_tiger(r, modifier, world, packet),
            _ => Ok(false),
        }
    }

    /// 与公共换房清理相邻，清除本房尚未确认的名单和投掷物，不删除已经生效的增益。
    pub(in crate::jobs) fn cancel_pending_buffs(&mut self) {
        self.awaiting_tiger = false;
        self.pending_taunt = None;
        self.double_throw = Default::default();
    }
}
use super::striker_status::{AIM, SHIFT, POWER};

/// 6DD1CA…6DD2E2 的 CNChangeStatus 只保存当前等级两列，失去技能时卸下。
pub(in crate::jobs) fn refresh_passive(r: &mut crate::character::runtime::CharacterRuntime, modifier: &mut crate::skill::SkillModifierChain) {
    if GetSkillLevel(&r.skills, POWER) <= 0 {
        r.common_skills.movement_bonus = None;
    }
    let changes = &mut r.common_skills.passive;
    changes.clear();
    if let Some(skill) = GetSkill(&r.skills, PHYSICAL_DEFENSE_UP).filter(|skill| skill.level > 0) {
        for (column, kind) in [(0, stat::PHYSICAL_DEFENSE), (1, stat::VITALITY)] {
            changes.push(crate::global::status::CreateChangeStatus(
                kind,
                false,
                GetLevelData(skill, column, skill.level, Some(modifier)) as f32,
            ));
        }
    }
}

pub(super) use crate::jobs::constants::fighter::STRONG_FIST;
pub(in crate::jobs) use crate::jobs::constants::fighter::SUPER_ARMOR;
pub(super) const STRONG_EQUIPMENT: &str = "equipment/character/fighter/custom/slowdownpowerup.equ";

/// 只开放已经闭合成功回调的原状态十四入口，其他 Fighter 增益继续拒绝收状态。
pub(in crate::jobs) fn accepts(id: i32) -> bool {
    if super::brawler::BUFFS.contains(&id) {return true;}
    matches!(id, STRONG_FIST | SUPER_ARMOR | AIM | SHIFT | super::nen_aura::WHITE_TIGER | super::grappler::DEFINITE)
}

/// 6F8F10/5BBC40 的期限、装备防御、体力与移速分别走公共 CNSuperArmor 属性投影。
fn finish_armor(
    skill: &CNRDSkill,
    env: &mut PlayerSkillEnvironment,
    armor: &mut crate::character::super_armor::SuperArmorAppendages,
    resources: &mut CharacterResources,
) -> Result<()> {
    anyhow::ensure!(
        skill.index == SUPER_ARMOR,
        "incorrect CNSuperArmorForFighter skill"
    );
    let duration = GetLevelData(skill, 0, skill.level, Some(env));
    let defense = GetLevelData(skill, 1, skill.level, Some(env));
    let vitality = GetLevelData(skill, 2, skill.level, Some(env));
    let movement = GetIntData(skill, 0, Some(env));
    armor.attach(
        Some(skill.index),
        3,
        1,
        true,
        resources.now_ms,
        duration,
        vec![
            crate::global::status::CreateChangeStatus(stat::VITALITY, false, vitality as f32),
            crate::global::status::CreateChangeStatus(stat::PHYSICAL_DEFENSE, false, defense as f32),
            crate::global::status::CreateChangeStatus(stat::MOVE_SPEED, true, movement as f32),
        ],
    );
    Ok(())
}

/// 6F8F10 在 CNSuperArmor::attach 的 SUPERARMOR 之后依次播放职业语音与成功音效。
fn armor_sounds(resources:&mut CharacterResources) {
    resources.play("FT_SUPERARMOR");
    resources.play("BUFF_SUPERARMOR");
}

/// 6F854F 在公共 Buff 入口之后追加职业语音，成功效果音由 +7B4 另行播放。
pub(in crate::jobs) fn start(id: i32, resources: &mut CharacterResources) {
    if id == super::brawler::POISON {
        resources.play("R_FT_POISON_SPREAD");
    }
    match id {
        STRONG_FIST => resources.play("FT_STRONG_FIST"),
        AIM => resources.play("FT_FATAL_SPOT"),
        SHIFT => resources.play("FT_SHIFT_MODE"),
        _ => {}
    }
}

/// 6F8F10 的三项 CNChangeStatus 共用期限；资源管理器取图标六，附加类别五。
pub(in crate::jobs) fn finish(
    skill: &CNRDSkill,
    env: &mut PlayerSkillEnvironment,
    effect: &mut TimedEffect,
    resources: &mut CharacterResources,
) -> Result<()> {
    if skill.index == AIM {
        // 6F9269..6F935B 的物理暴击和攻击时 STUCK 分别取第零列和第二列的负值。
        effect.clear_on_death = false;
        effect.duration = GetLevelData(skill, 1, skill.level, Some(env));
        effect.icon = 10;
        for (column, kind, sign) in [(0, stat::PHYSICAL_CRITICAL, 1.), (2, stat::STUCK, -1.)] {
            let value = GetLevelData(skill, column, skill.level, Some(env));
            effect.changes.push(crate::global::status::CreateChangeStatus(
                kind,
                false,
                (f64::from(value) * sign * f64::from(0.1_f32)) as f32,
            ));
        }
        effect.register_skill(7);
        resources.play("BUFF_FATAL_POINT");
        return Ok(());
    }
    if skill.index == SHIFT {
        // 6F93FE → 5CC110。+40 为 9A00B0，死亡不单独清掉次数。
        effect.clear_on_death = false;
        effect.duration = GetLevelData(skill, 1, skill.level, Some(env));
        effect.stock = Some(GetLevelData(skill, 0, skill.level, Some(env)));
        effect.icon = 49;
        return Ok(());
    }
    if skill.index == super::grappler::DEFINITE {
        // 6F9B78…6F9C59。期限、图标与施放成功时的临时装备分开管理。
        effect.duration = GetLevelData(skill, 0, skill.level, Some(env));
        effect.icon = 0x19;
        effect.clear_on_death = false;
        return Ok(());
    }
    if skill.index == super::nen_aura::WHITE_TIGER {
        // 6F9DA2…6F9F99 自身的 CNChangeStatus 负责变身期限；队友属性由范围消息单独挂接。
        // 6F9DA2 的 34h 是 4F5920 的构造参数，+50 挂接时没有传入图标。
        effect.hide_icon = true;
        effect.clear_on_death = false;
        // 6F9F77 → 6F9F85 的第三实参为零。6E2A60 另挂的范围减伤才允许驱散。
        effect.dispellable = false;
        effect.duration = GetLevelData(skill, 7, skill.level, Some(env));
        resources.play("FT_NEN_TIGER");
        return Ok(());
    }
    if matches!(skill.index, super::brawler::POISON | super::brawler::DOUBLE_THROW) {
        effect.clear_on_death = false;
        effect.duration = GetLevelData(skill, 0, skill.level, Some(env));
        effect.icon = if skill.index == super::brawler::POISON { 8 } else { 0x16 };
        return Ok(());
    }
    anyhow::ensure!(skill.index==STRONG_FIST, "unsupported Fighter buff");
    // 4F5920 安装 D20144，死亡入口 4CD500 调用的 +40 为 9A00B0 空返回。
    effect.clear_on_death=false;
    effect.duration = GetLevelData(skill, 0, skill.level, Some(env));
    effect.icon = 6;
    let speed = GetIntData(skill, 0, Some(env)) as f32;
    effect.changes = vec![
        crate::global::status::CreateChangeStatus(stat::ATTACK_SPEED, false, -speed),
        crate::global::status::CreateChangeStatus(
            stat::STRENGTH,
            false,
            GetLevelData(skill, 1, skill.level, Some(env)) as f32,
        ),
        crate::global::status::CreateChangeStatus(
            stat::EXTRA_SPEED_RATE,
            false,
            (f64::from(speed) * f64::from(-0.001_f32)) as f32,
        ),
    ];
    effect.register_skill(5);
    resources.class_hit_scale =
        (f64::from(GetIntData(skill, 1, Some(env)) as f32) * f64::from(0.01_f32)) as f32;
    resources.play("BUFF_POWERFIST");
    Ok(())
}
