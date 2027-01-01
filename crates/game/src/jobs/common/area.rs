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
                .reduction=Some(reduction.into());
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
fn icon_layers(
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
            alpha: None,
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
    start: i32,
    slot: Option<i32>,
    icon: i32,
}

impl TimedIcon {
    /// 5790D0 通过 +7C 读取每个附加的 +58，取最低空位。起始动画播完后位置仍可能被占用。
    pub(crate) fn free_slot<'a>(icons: impl Iterator<Item = &'a Self> + Clone) -> i32 {
        let mut slot = 0;
        while icons.clone().any(|icon| icon.slot == Some(slot)) {
            slot += 1;
        }
        slot
    }

    /// 范围附加在怪物头顶使用受体的空位，只共享施法者已装载的 ANI。
    pub(crate) fn new(
        source: &CommonSkills,
        effect: &AreaChange,
        height: i32,
        slot: i32,
    ) -> Result<Self> {
        Self::start(source, effect.icon, effect.start, height, slot)
    }
    /// 57918C 在刚挂接时写入位置，起始三层使用同一时刻和高度。
    pub(crate) fn start(
        source: &CommonSkills,
        icon: i32,
        now: i32,
        height: i32,
        slot: i32,
    ) -> Result<Self> {
        let mut value = Self {
            clips: source.clips.clone(),
            visuals: vec![],
            start: now,
            slot: Some(slot),
            icon,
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
    /// 578ED1..578EF9 先检查临期，只有之前已释放 +58 才申请结束动画。
    /// 短时附加以及跳过释放窗口的更新不会在同一帧释放位置又重新占用。
    pub(crate) fn advance(&mut self, now: i32, end: i32) -> Result<bool> {
        for v in &mut self.visuals {
            ProcAnimation(&mut v.animation, now)?;
        }
        self.visuals.retain(|v| !IsEnd(&v.animation));
        let age = now.wrapping_sub(self.start);
        let duration = end.wrapping_sub(self.start);
        if duration != 0 && age >= duration.wrapping_sub(1200) {
            return Ok(self.slot.is_none());
        }
        if age >= 1000 {
            self.slot = None;
        }
        Ok(false)
    }

    /// 57942C 写回本次选中的位置，后续更新不再重复进入 579400。
    pub(crate) fn begin_fade(&mut self, now: i32, height: i32, slot: i32) -> Result<()> {
        self.slot = Some(slot);
        icon_layers(
            &self.clips,
            &mut self.visuals,
            now,
            height + (slot + 1) * ICON_SPACING,
            self.icon,
            true,
        )
    }
}

/// 幻盾只替换自身，在挂接点以单精度常量截断，再与 5CC270 的整数减伤按加入顺序组合。
#[test]
fn creature_guard_order() -> Result<()> {
    let mut c = CommonSkills::default();
    c.creature_damage_guard(0, 2000, 50);
    assert_eq!(c.adjust_damage(100), 51);
    c.append_projection(-1, 0, 3000, Vec::new()).reduction = Some(25.into());
    assert_eq!(c.adjust_damage(100), 39);
    c.creature_damage_guard(100, 2000, 50);
    assert_eq!(c.adjust_damage(100), 38);
    assert_eq!(c.damage_reductions().count(), 2);
    c.tick(2099, 0, false)?;
    assert_eq!(c.adjust_damage(100), 38);
    c.tick(2100, 0, false)?;
    assert_eq!(c.adjust_damage(100), 75);
    c.tick(3000, 0, false)?;
    assert_eq!(c.adjust_damage(100), 100);
    Ok(())
}
