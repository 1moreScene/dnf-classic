//! 6EC9B0 与 6F8F10 的 CNFighter 状态十四成功回调，临时装备与附加属性分别沿公共消费者。
use crate::{
    character::{
        player_skill_environment::PlayerSkillEnvironment, runtime_resources::CharacterResources,
    },
    jobs::common::TimedEffect,
    skill::CNRDSkill,
};
use anyhow::Result;
use dnf_pvf::equipment::ChangeStatus;

pub(super) const STRONG_FIST: i32 = 37;
pub(in crate::jobs) const SUPER_ARMOR: i32 = 20;
pub(super) const STRONG_EQUIPMENT: &str = "equipment/character/fighter/custom/slowdownpowerup.equ";

/// 只开放已经闭合成功回调的原状态十四入口，其他 Fighter 增益继续拒绝收状态。
pub(in crate::jobs) fn accepts(id: i32) -> bool {
    matches!(id, STRONG_FIST | SUPER_ARMOR)
}

/// 6F8F10/5BBC40 的期限、装备防御、体力与移速分别走公共 CNSuperArmor 属性投影。
pub(in crate::jobs) fn finish_armor(skill:&CNRDSkill,env:&mut PlayerSkillEnvironment,
    armor:&mut crate::character::super_armor::SuperArmorAppendages,resources:&mut CharacterResources)->Result<()> {
    anyhow::ensure!(skill.index==SUPER_ARMOR,"incorrect CNSuperArmorForFighter skill");
    let duration=skill.level_data(0,skill.level,Some(env));
    let defense=skill.level_data(1,skill.level,Some(env));
    let vitality=skill.level_data(2,skill.level,Some(env));
    let movement=skill.static_data(0,Some(env));
    armor.attach(Some(skill.index),3,1,true,resources.now_ms,duration,vec![
        ChangeStatus{kind:3,percent:false,value:vitality as f32},
        ChangeStatus{kind:5,percent:false,value:defense as f32},
        ChangeStatus{kind:11,percent:true,value:movement as f32},
    ]);
    Ok(())
}

/// 6F8F10 在 CNSuperArmor::attach 的 SUPERARMOR 之后依次播放职业语音与成功音效。
pub(in crate::jobs) fn armor_sounds(resources:&mut CharacterResources) {
    resources.play("FT_SUPERARMOR");
    resources.play("BUFF_SUPERARMOR");
}

/// 6F854F 在公共 Buff 入口之后追加职业语音，成功效果音由 +7B4 另行播放。
pub(in crate::jobs) fn start(id: i32, resources: &mut CharacterResources) {
    if id == STRONG_FIST {
        resources.play("FT_STRONG_FIST");
    }
}

/// 6F8F10 的三项 CNChangeStatus 共用期限；资源管理器取图标六，附加类别五。
pub(in crate::jobs) fn finish(
    skill: &CNRDSkill,
    env: &mut PlayerSkillEnvironment,
    effect: &mut TimedEffect,
    resources: &mut CharacterResources,
) -> Result<()> {
    anyhow::ensure!(skill.index==STRONG_FIST, "unsupported Fighter buff");
    // 4F5920 安装 D20144，死亡入口 4CD500 调用的 +40 为 9A00B0 空返回。
    effect.clear_on_death=false;
    effect.duration = skill.level_data(0, skill.level, Some(env));
    effect.icon = 6;
    let speed = skill.static_data(0, Some(env)) as f32;
    effect.changes = vec![
        ChangeStatus {
            kind: 10,
            percent: false,
            value: -speed,
        },
        ChangeStatus {
            kind: 0,
            percent: false,
            value: skill.level_data(1, skill.level, Some(env)) as f32,
        },
        ChangeStatus {
            kind: 30,
            percent: false,
            value: (f64::from(speed) * f64::from(-0.001_f32)) as f32,
        },
    ];
    resources.class_hit_scale =
        (f64::from(skill.static_data(1, Some(env)) as f32) * f64::from(0.01_f32)) as f32;
    resources.play("BUFF_POWERFIST");
    Ok(())
}
