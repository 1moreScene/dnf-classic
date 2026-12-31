//! 男女枪炮师共用。重火器的攻击倍率、命中率及拔枪判交与当前武器种类无关。
use crate::character::movement_control::RateSource;
use crate::global::animation::{CreateAnimation, ProcAnimation, Rewind};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::{
    character::{
        action_entry::ActionEntryEnvironment, motion_player::AttackSelection,
        runtime::CharacterRuntime,
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    numeric::truncate_i32,
    passive_object::EffectClip,
    skill::{SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result};
use dnf_pvf::{Archive, ani::Animation};
use std::collections::BTreeMap;

const HEAVY_WEAPON_MASTERY: i32 = 44;
const SUB_WEAPON_MASTERY: i32 = 21;
pub(super) const MIRACLE_VISION: i32 = 62;

/// 70B370…70B50F 男女枪手共用奥义加级和重火器精通。先恢复旧倍率，再按当前等级逐列写入。
pub(in crate::jobs) fn apply_mastery(
    skills: &mut SkillCollection,
    modifier: &mut SkillModifierChain,
) {
    skills.apply_passive_bonus(HEAVY_WEAPON_MASTERY, modifier);
    skills.restore_passive_mp_rates();
    if let Some(s) = GetSkill(skills, SUB_WEAPON_MASTERY).filter(|s| s.level > 0) {
        let rate = (1.
            - f64::from(GetLevelData(s, 0, s.level, Some(modifier))) * f64::from(0.01_f32))
            as f32;
        for col in 0..crate::global::skill::GetCustomIntDataSize(s) {
            let target = GetIntData(
                &skills.skills[&SUB_WEAPON_MASTERY],
                col as i32,
                Some(modifier),
            );
            skills.apply_passive_mp_rate(target, rate);
        }
    }
}

/// 728B73…728BDB 在施放完成时缓存的第 2 列，705590 先用单精度保存增幅后的倍率。
pub(crate) fn power_rate(r: &CharacterRuntime) -> f32 {
    let Some([_, boost]) = r.common_skills.parameters(MIRACLE_VISION) else {
        return 1.;
    };
    1. + boost as f32 * 0.01
}
/// 6FF240 读取 +34F4；本版 ATK 的 STUCK 使用百分数而非概率小数。
pub(crate) fn accuracy(r: &CharacterRuntime) -> f32 {
    r.common_skills
        .parameters(MIRACLE_VISION)
        .map_or(0., |[aim, _]| aim as f32 * 0.1)
}
/// 705590 的调用者对固定伤害乘倍率后向零截断。
pub(crate) fn power(r: &CharacterRuntime, value: i32) -> i32 {
    truncate_i32(f64::from(value) * f64::from(power_rate(r)))
}
/// 67B55F 先乘倍率再减 100，低于百分百时截断顺序会影响结果。
pub(crate) fn bonus(rate: impl Into<f64>, percent: i32) -> i32 {
    truncate_i32(rate.into() * f64::from(percent) - 100.)
}

/// 706CF0 缓存已核对的两帧图像几何。技能虚表和装备变化仍在每次拔枪时查询。
#[derive(Default)]
pub(super) struct DrawAttack {
    female: bool,
    handle: Option<u32>,
    bounds: BTreeMap<String, [Option<[i32; 4]>; 2]>,
}

impl DrawAttack {
    /// 706D0F…706D37 女枪两帧比男枪晚一帧，未学时也要清除同一对帧。
    fn first_frame(&self) -> usize {
        2 + usize::from(self.female)
    }

    /// 70615B 武器方向前插入 AT；从同一层 ANI 的帧和 IMG 裁剪框恢复拔击范围。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        female: bool,
    ) -> Result<()> {
        self.female = female;
        if self.handle.is_some() || GetSkillLevel(&r.skills, 34) <= 0 {
            return Ok(());
        }
        let frames = crate::animation::bounds::BodyFrames::default();
        let prefix = if female { "at" } else { "" };
        let mut manifests = vec!["gunner-skill-resources.json", "job-resources.json"];
        manifests.push(if female {
            "at_launcher-resources.json"
        } else {
            "gunner-launcher-resources.json"
        });
        for (weapon, dir) in [
            ("gatling", "frontrapid"),
            ("gatling", "uprapid"),
            ("flamethrower", "frontrapid"),
            ("flamethrowerboost", "frontrapid"),
            ("laserrifleeffect", "frontrapid"),
            ("steyrheavyrifle", "frontonce"),
            ("stinger", "uponce"),
        ] {
            for layer in ["a", "b"] {
                let path = format!(
                    "character/gunner/effect/animation/subweapon/{weapon}/{prefix}{dir}1{layer}.ani"
                );
                let source = Animation::parse(&a.read(&path)?)?;
                let mut pair = [None; 2];
                for (i, slot) in pair.iter_mut().enumerate() {
                    *slot = frames.attack_image(a, &manifests, &source, i + self.first_frame())?;
                }
                self.bounds.insert(path, pair);
            }
        }
        self.handle = r.resources.load_attack(a, AttackSelection::Extra(4))?;
        Ok(())
    }
}

/// 706D40…706FF7 清空当前主体的两帧，再按实际武器层取图像矩形；7072BE 排除 BBQ。
pub(super) fn draw_attack(
    r: &mut CharacterRuntime,
    m: &mut SkillModifierChain,
    draw: &DrawAttack,
    id: i32,
    layers: [&EffectClip; 2],
) -> Result<()> {
    if id != 14
        && let Some(s) = GetSkill(&r.skills, 34).filter(|s| s.level > 0)
    {
        let rate = power_rate(r);
        let percent = GetAttackBonusRate(s, 2, Some(m));
        let fixed = GetPower(s, 0, Some(m));
        r.resources.install_attack_info(draw.handle)?;
        let atk = &mut r.resources.motions.attack;
        basic::set_skill_damage(atk, percent, fixed)?;
        SetCurrentAttackBonusRate(atk, bonus(rate, percent));
    }
    if id == 14 {
        return Ok(());
    }
    draw.rebuild(r, layers)
}

impl DrawAttack {
    /// 7083AC 切换方向只重算框，不能清空本次拔击的已命中目标。
    pub(super) fn rebuild(&self, r: &mut CharacterRuntime, layers: [&EffectClip; 2]) -> Result<()> {
        let mut boxes: [Vec<[i32; 6]>; 2] = Default::default();
        if GetSkillLevel(&r.skills, 34) > 0 {
            for layer in layers {
                let bounds = self
                    .bounds
                    .get(layer.path)
                    .context("missing subweapon frame geometry")?;
                for (frame, rect) in boxes.iter_mut().zip(bounds) {
                    if let Some([x, z, w, h]) = *rect {
                        frame.push([x, -15, z, w, 30, h]);
                    }
                }
            }
        }
        r.resources
            .motions
            .replace_attack_boxes(self.first_frame(), &boxes)
    }
}

/// 7055C9…705640 只对 DD4D54 中的技能再查超温重火器，先加潜能、再加当前等级列。
pub(crate) fn skill_power_rate(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    skill: i32,
) -> f64 {
    f64::from(power_rate(r)) + super::at_launcher_overheat::attack_bonus(r, m, skill)
}
/// 705590 共用技能倍率供原生物件在命中、发射等不同时点查询。
pub(crate) use skill_power_rate as attack_rate;

/// 71074F…7107BF 允许双轴移动，步行属性只乘 L3 的千分比，射击时钟仍按原速。
pub(super) fn focus_movement(r: &mut CharacterRuntime, speed: i32) -> Result<()> {
    r.movement.set_walking_axes([1.; 2], &mut r.physics)?;
    r.movement.SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::Fixed as i32],
        [1000, 1000],
        [speed as f32 * 0.001, 1.],
        &mut r.physics,
        &mut r.resources,
    )
}

/// 728B00…728B19 选择本职业临时 EQU；施放时的三层特效仍只有男枪加载。
fn buff_equipment(female: bool) -> &'static str {
    if female {
        "equipment/character/gunner/at_custom/subweaponstuckdown.equ"
    } else {
        "equipment/character/gunner/custom/subweaponstuckdown.equ"
    }
}

/// 4F7670 以共享装备缓存展开 LAY。学习表刷新时复用现有资源，不提前挂到角色身上。
pub(super) fn cache_equipment(a: &Archive, r: &mut CharacterRuntime, female: bool) -> Result<()> {
    if GetSkillLevel(&r.skills, MIRACLE_VISION) > 0 {
        r.resources.motions.temporary_equipment.cache(
            a,
            buff_equipment(female),
            if female { 5 } else { 2 },
        )?;
    }
    Ok(())
}

/// 728B2F…728BF2 在正常结束施法时重挂两组原始记录，不在中断时显示或叠层。
pub(in crate::jobs) fn attach_buff(r: &mut CharacterRuntime, id: i32, female: bool) -> Result<()> {
    if id != MIRACLE_VISION {
        return Ok(());
    }
    let path = buff_equipment(female);
    r.resources
        .motions
        .temporary_equipment
        .activate(path, true)?;
    r.skill_effects.launcher_equipment = Some(path);
    r.resources.play("MIRACLE_BUFF");
    Ok(())
}

/// 71AABB…71AB01 按附加对象的有效性撤销临时装备，换房和驱散都交给同一个检查。
pub(in crate::jobs) fn advance_buff(r: &mut CharacterRuntime, e: &mut PlayerEffects) -> Result<()> {
    if let Some(range) = e.launcher_buff.clone() {
        for layer in &mut e.animations[range] {
            layer.inherit_speed(r)?;
        }
    }
    if let Some(path) = r.skill_effects.launcher_equipment
        && !r.common_skills.active(MIRACLE_VISION)
    {
        r.resources
            .motions
            .temporary_equipment
            .activate(path, false)?;
        r.skill_effects.launcher_equipment = None;
    }
    Ok(())
}

/// 71A058…71A1B4 的三层施放动画只存在于状态十四，层号独立于普通施法进度。
pub(super) fn load_buff(a: &Archive, e: &mut PlayerEffects, now: i32) -> Result<()> {
    if e.launcher_buff.is_some() {
        return Ok(());
    }
    let first = e.animations.len();
    for (name, layer) in [("eye_effect", -1), ("eye_ligit", 1), ("hand_effect", 2)] {
        let path = format!("character/gunner/effect/animation/subweaponstuckdown/{name}.ani");
        let clip =
            crate::animation::AnimationClip::from_animation(&Animation::parse(&a.read(&path)?)?)?;
        e.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer,
            path,
            animation: CreateAnimation(clip.into(), now)?,
            attached: false,
            offset: [0; 2],
            scale: 1.,
        });
    }
    e.launcher_buff = Some(first..e.animations.len());
    Ok(())
}
/// 重入施法时重启本次动画，打断只撤销本次动作的层。
pub(in crate::jobs) fn buff_layers(
    e: &mut PlayerEffects,
    now: i32,
    speed: Option<f32>,
) -> Result<()> {
    if let Some(slots) = e.launcher_buff.clone() {
        for layer in &mut e.animations[slots] {
            if let Some(percent) = speed {
                Rewind(&mut layer.animation, now)?;
                layer.animation.set_speed(percent)?;
                ProcAnimation(&mut layer.animation, now)?;
            }
            layer.attached = speed.is_some();
        }
    }
    Ok(())
}
