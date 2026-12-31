//! 范围技能的目标附加状态。接收目标拥有自己的时钟，移动、死亡或施法者离场不重新选敌。
use crate::global::animation::{IsEnd, ProcAnimation};
use super::*;
use std::sync::Arc;

pub(crate) struct AreaChange {
    pub target: [u16; 2],
    pub skill: i32,
    pub kind: i32,
    pub change: ChangeStatus,
    pub reduction: Option<i32>,
    pub start: i32,
    pub duration: i32,
    pub icon: i32,
    pub sound: &'static str,
}

impl CommonSkills {
    /// 场景只在已经收到范围效果时收集可投递的玩家和 APC。
    pub fn has_area_changes(&self) -> bool {
        !self.priest_gifts.is_empty() || !self.party_deliveries.is_empty() || self.detonation.is_some() || !self.camouflage_targets.is_empty() || self.dispel.is_some() || self.taunt.is_some() || self.sacrifice.is_some() || !self.area_changes.is_empty()
    }
}

/// 5CC270 先按有符号整数算出本次扣除份额，再从原始伤害减去该份额。
pub(crate) fn reduce_damage(damage:i32,percent:i32)->i32 {
    damage.wrapping_sub(damage.wrapping_mul(percent)/100)
}

impl AreaChange {
    /// 4EA520 向其他身份投递时，接收者的同号技能属于独立实例。
    pub(crate) fn apply(self, target: &mut CharacterRuntime) -> Result<()> {
        self.apply_to(target, false)
    }

    /// 578F40 将属性和开始图标附给收到效果的活动角色，本人和场景中其他角色走同一入口。
    pub(in crate::jobs) fn apply_to(self, target: &mut CharacterRuntime, own: bool) -> Result<()> {
        if target.hp.dead || self.duration <= 0 {
            return Ok(());
        }
        let c = &mut target.common_skills;
        if let Some(reduction)=self.reduction {
            // 6E2A60 的 A1h 属于减伤父对象，6E2AB0、6E2ACF 的移速子项期限和分类都为零。
            c.replace_foreign(self.kind,self.skill,self.start,self.duration,vec![self.change])
                .reduction=Some(reduction);
            return Ok(());
        }
        // 7867F8、786818 经 D2028C +50 以第 6 类互斥且可驱散，不占受体本职同号技能。
        c.replace_foreign(self.kind, self.skill, self.start, self.duration, vec![self.change])
            .bound = own;
        c.show_timed_icon(self.skill, self.icon, self.start, target.height)?;
        target.resources.play(ICON_SOUND);
        target.resources.play(self.sound);
        Ok(())
    }
}

/// 579160、579400 按相同的主图与光晕顺序播放，只有图标层改用 BuffIcon 的指定帧。
pub(super) fn icon_layers(
    clips: &[EffectClip],
    visuals: &mut Vec<Visual>,
    now: i32,
    z: i32,
    icon: i32,
    ending: bool,
) -> Result<()> {
    let range = if ending { 5..7 } else { 2..5 };
    for layer in range {
        let clip = clips.get(layer).context("missing buff icon clip")?;
        visuals.push(Visual {
            projected_height: 0.,
            alpha:None,
            path: clip.path,
            animation: clip.start(now)?,
            offset: [0, 0, z],
            icon: matches!(layer, 2 | 5).then_some(icon),
        });
    }
    Ok(())
}

pub(crate) struct TimedIcon {
    clips: Arc<[EffectClip]>,
    pub visuals: Vec<Visual>,
    slot: i32,
    icon: i32,
    ending: bool,
}

impl TimedIcon {
    /// 5790D0 通过 +7C 查询仍在播放的附加图标。入场与离场之间不占位置。
    pub(super) fn slot(&self) -> Option<i32> {
        (!self.visuals.is_empty()).then_some(self.slot)
    }

    /// 5790D0 按仍在播放的图标数设置怪物头顶层次，只共享施法者已经装载的 ANI。
    pub(crate) fn new(
        source: &CommonSkills,
        effect: &AreaChange,
        height: i32,
        slot: i32,
    ) -> Result<Self> {
        Self::start(source,effect.icon,effect.start,height,slot)
    }
    /// 5790D0 恢复类附加对象同样在目标头顶播放，图标时钟独立于能力变化。
    pub(crate) fn start(source:&CommonSkills,icon:i32,now:i32,height:i32,slot:i32)->Result<Self>{
        let mut value = Self {
            clips: source.clips.clone(),
            visuals: vec![],
            slot,
            icon,
            ending: false,
        };
        icon_layers(
            &value.clips,
            &mut value.visuals,
            now,
            height + (slot + 1) * ICON_SPACING,
            icon,
            false,
        )?;
        Ok(value)
    }
    /// 578EA0 在剩余 1200 毫秒时播放消失阶段。图标时钟不改变属性的终止时间。
    pub(crate) fn advance(&mut self, now: i32, end: i32, height: i32, slot: i32) -> Result<()> {
        for v in &mut self.visuals {
            ProcAnimation(&mut v.animation, now)?;
        }
        self.visuals.retain(|v| !IsEnd(&v.animation));
        if !self.ending && (1..=1200).contains(&end.wrapping_sub(now)) {
            self.slot = slot;
            icon_layers(
                &self.clips,
                &mut self.visuals,
                now,
                height + (slot + 1) * ICON_SPACING,
                self.icon,
                true,
            )?;
            self.ending = true;
        }
        Ok(())
    }
}
