//! CNMage 共用的亲和、实验档位和糖果附加。
use crate::jobs::constants::mage as skill_id;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind};
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::{
    character::{
        action_entry::ActionEntryEnvironment, runtime::CharacterRuntime,
        runtime_resources::ActionOutput,
    },
    jobs::player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    passive_object::EffectClip,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::Archive;

pub(crate) mod broom;
/// 糖果库存和 1Ah 通知共用 SKL 的技能号。
pub(in crate::jobs) use crate::jobs::constants::mage::CANDY_SKILL;
pub(crate) mod devices;
pub(crate) mod potions;
#[cfg(test)]
#[path = "witch_test.rs"]
mod tests;

/// 740A22、740EEA、740F14 和装置各入口在费用通过后，05 发出前写入本次档位。
pub(in crate::jobs) fn prepare(r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
    broom::prepare(r, m)?;
    potions::prepare(r, m)?;
    devices::prepare(r, m)
}

/// 72BDB6..72BF23 在魔法秀的整数结果上再乘一次亲和修正。
pub(super) fn cool_time_rate(
    r: &CharacterRuntime,
    id: i32,
    m: &mut SkillModifierChain,
) -> Option<i32> {
    let (passive, column) = match id {
        skill_id::DISPEL => (skill_id::FRIENDLY_JOL, 3),
        skill_id::PROVOCATION_DOLL if GetSkillLevel(&r.skills, skill_id::IMPROVED_SHURURU) > 0 => (skill_id::FRIENDLY_JOL, 5),
        skill_id::TRANSFORM_FLAPPER => (skill_id::FRIENDLY_BLACK_CAT, 7),
        _ => return None,
    };
    let s = GetSkill(&r.skills, passive).filter(|s| s.level > 0)?;
    Some(GetLevelData(s, column, s.level, Some(m)))
}

/// 733030 的第二次随机只在本次已经成功且学过成功预感时发生，时长取对应施放技能的静态列。
pub(crate) fn experiment(
    r: &mut CharacterRuntime,
    id: i32,
    m: &mut SkillModifierChain,
) -> Result<i32> {
    experiment_with(r, id, m, |r| (r.damage.random_value() % 1000) as i32)
}

/// 保留原调用先后，原指令对照测试仅替换 92B830 的输入。
fn experiment_with(
    r: &mut CharacterRuntime,
    id: i32,
    m: &mut SkillModifierChain,
    mut draw: impl FnMut(&mut CharacterRuntime) -> i32,
) -> Result<i32> {
    ensure!(r.controlling, "experiment requires controller");
    let column = [
        skill_id::ENHANCED_MAGIC_MISSILE,
        skill_id::TRANSFORM_FLAPPER,
        skill_id::IMPROVED_SHURURU,
        skill_id::ACID_CLOUD_SKILL,
        skill_id::LAVA_POTION,
        skill_id::ANTI_GRAVITY_STARTER,
        skill_id::HEATING_FURNACE,
        skill_id::MEGA_DRILL,
        skill_id::FLUORE_COLLIDER,
    ]
        .iter()
        .position(|&s| s == id)
        .context("invalid experiment skill")? as i32;
    let (mut success, mut great) = super::spells::thresholds(r, id, m)?;
    let now = r.resources.now_ms;
    let stock = r.common_skills.remaining_stock(CANDY_SKILL, now);
    if stock > 0 {
        let s = GetSkill(&r.skills, CANDY_SKILL).context("missing candy skill")?;
        success = success.wrapping_add(GetLevelData(s, 2, s.level, Some(m)));
        great = great.wrapping_add(GetLevelData(s, 3, s.level, Some(m)));
        let left = stock - 1;
        write_stock(r, left);
        if let Some(identity) = r.network_identity {
            r.common_skills.stock_notifications.push(SkillEffectPacket {
                identity,
                skill: CANDY_SKILL as u8,
                data: [left as u8],
            });
        }
    }
    let roll = draw(r);
    let Some(s) = GetSkill(&r.skills, skill_id::SUCCESS_PREMONITION).filter(|s| s.level > 0) else {
        return Ok(super::spells::grade_from_draw(success, great, roll));
    };
    if r.common_skills.effect_clock(skill_id::SUCCESS_PREMONITION, now).is_some() {
        success = success.wrapping_add(GetLevelData(s, 1, s.level, Some(m)));
        great = great.wrapping_add(GetLevelData(s, 2, s.level, Some(m)));
    }
    let grade = super::spells::grade_from_draw(success, great, roll);
    if grade != 0 {
        let chance = GetLevelData(s, 0, s.level, Some(m));
        if draw(r) < chance {
            let duration = GetIntData(&r.skills.skills[&skill_id::SUCCESS_PREMONITION], column, Some(m));
            r.common_skills.timed_changes(skill_id::SUCCESS_PREMONITION, now, duration, vec![]);
        }
    }
    Ok(grade)
}

/// 5D9590 清零立即停组 27，视觉还可继续 300 毫秒。
fn write_stock(r: &mut CharacterRuntime, left: i32) -> bool {
    if !r.common_skills.set_stock(CANDY_SKILL, r.resources.now_ms, left, 300) {
        return false;
    }
    if left == 0 {
        r.resources.stop_sound_group(27);
    }
    true
}

/// 73A87C 只接受有效附加的 1A 正文，不在观察席复抽随机数。
pub(in crate::jobs) fn receive_candy(r: &mut CharacterRuntime, p: SkillEffectPacket<1>) -> bool {
    !IsMyControlObject(r)
        && !r.hp.dead
        && r.network_identity == Some(p.identity)
        && i32::from(p.skill) == CANDY_SKILL
        && write_stock(r, i32::from(p.data[0]))
}

impl PlayerCharacter {
    /// 72DFD0..72E01E 仅使用控制角色的第零槽和图标六。
    pub fn candy_gauge(&self) -> Option<crate::jobs::common::CountedGauge> {
        self.profession.mage()?;
        let r = &self.runtime;
        if !IsMyControlObject(r) {
            return None;
        }
        r.common_skills.counted_gauge(skill_id::CANDY_SKILL, 0, 6, r.resources.now_ms)
    }
}

#[derive(Default)]
pub(super) struct Candy {
    first: Option<usize>,
    active: bool,
    looping: bool,
    ending: bool,
}

/// 5D91E0 按出现、三层持续、退出的绘制顺序保存动画，时钟独立于主体。
const CANDY: [&str; 5] = [
    "character/mage/effect/animation/sweetcandybar/start.ani",
    "character/mage/effect/animation/sweetcandybar/candy-dodge.ani",
    "character/mage/effect/animation/sweetcandybar/candy-normal.ani",
    "character/mage/effect/animation/sweetcandybar/powder.ani",
    "character/mage/effect/animation/sweetcandybar/end.ani",
];

impl Candy {
    /// 5D9180 重新施放重用五个实例，换装刷新不重复挂接。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.first.is_some() {
            return Ok(());
        }
        let first = fx.animations.len();
        for path in CANDY {
            let animation = EffectClip::load(a, path)?.start(r.resources.now_ms)?;
            fx.persistent_slots.insert(fx.animations.len());
            fx.animations.push(EffectAnimation {
                path: path.into(),
                animation,
                variation: None,
                ground: false,
                alpha: None,
                attached: false,
                scale: 1.,
                offset: [0, -90],
                layer: 1,
            });
        }
        self.first = Some(first);
        Ok(())
    }

    /// 75221C 真正出手才创建 A5 附加，持续时间和次数分别取 L0、L1。
    pub(super) fn begin(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let s = GetSkill(&r.skills, CANDY_SKILL)
            .filter(|s| s.level > 0)
            .context("candy not learned")?;
        let [duration, stock] = [0, 1].map(|c| GetLevelData(s, c, s.level, Some(m)));
        let first = self.first.context("missing candy layers")?;
        for e in &mut fx.animations[first..first + 5] {
            e.attached = false;
            e.alpha = None;
        }
        if self.looping {
            r.resources.stop_sound_group(27);
        }
        r.resources.play("WZ_SWEET_CANDYBAR");
        r.resources.play("SWEETCANDYBAR_CREATE");
        r.common_skills.timed_stock(CANDY_SKILL, now, duration, stock, true);
        self.active = true;
        self.looping = false;
        self.ending = false;
        let e = &mut fx.animations[first];
        Rewind(&mut e.animation, now)?;
        ProcAnimation(&mut e.animation, now)?;
        e.attached = true;
        e.offset = [45, -65];
        Ok(())
    }

    /// 5D9330 从起手的第 2 帧切到头顶三层，最后 300 毫秒追加消失层。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if !self.active {
            return Ok(());
        }
        let first = self.first.context("missing candy animation")?;
        let layers = &mut fx.animations[first..first + 5];
        let now = r.resources.now_ms;
        let Some((age, duration, stock)) = r.common_skills.stock_clock(skill_id::CANDY_SKILL, now) else {
            for e in layers {
                e.attached = false;
            }
            self.active = false;
            r.resources.stop_sound_group(27);
            return Ok(());
        };
        if !self.looping {
            ProcAnimation(&mut layers[0].animation, now)?;
            if !IsEnd(&layers[0].animation)
                && GetAnimationFrameIndex(&layers[0].animation).unwrap_or(0) < 2
            {
                return Ok(());
            }
            layers[0].attached = false;
            for e in &mut layers[1..4] {
                Rewind(&mut e.animation, now)?;
                e.attached = true;
            }
            self.looping = true;
            if stock > 0 {
                r.resources
                    .outputs
                    .push(ActionOutput::StatusLoop("SWEETCANDYBAR_LOOP".into(), 27));
            }
        }
        if age <= 500 {
            layers[2].alpha = Some(crate::random::interpolate_range(255., 50., age, 500) as u8);
        } else if duration - age <= 300 {
            layers[2].alpha =
                Some(crate::random::interpolate_range(50., 255., age - 300, age) as u8);
        }
        if !self.ending && duration - age <= 300 {
            self.ending = true;
            Rewind(&mut layers[4].animation, now)?;
            layers[4].attached = true;
            r.resources.play("SWEETCANDYBAR_DISAPPEARANCE");
        }
        Ok(())
    }
}
