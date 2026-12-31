//! 712E20 的角色附加跨动作持有原装填期限；剩余次数为零时仍可能有待引爆的独立对象。
use super::{CNRDSkill, CharacterRuntime, Remote, SkillModifierChain, StaticColumn};
use super::{Creation, Key};
use crate::global::object::IsMyControlObject;
use crate::global::skill::GetIntData;
use crate::jobs::common::CountedGauge;
use crate::skill::CNSkillLoad;

pub(super) struct Inventory {
    expires: i32,
    duration: i32,
    // 708BC0 只用公共余量。S1 是装配总期限，与手雷投掷间隔无关。
    pub(super) load: CNSkillLoad,
    // 15h 可能晚于动作退出。附着资格随本次装配失效，过房单独撤销。
    pub(super) expected: Option<(Creation, Key, [i32; 3])>,
}
impl Inventory {
    /// 首次装配从当前技能取 S1 和 S2，续投和换房都不重置。
    pub(super) fn equip(s: &CNRDSkill, m: &mut SkillModifierChain, now: i32) -> Self {
        let duration = GetIntData(s, StaticColumn::DurationMs as i32, Some(m));
        let mut load = CNSkillLoad::default();
        load.reload(GetIntData(s, StaticColumn::Stock as i32, Some(m)));
        Self {
            duration,
            expires: now.wrapping_add(duration),
            load,
            expected: None,
        }
    }
    /// 原时钟使用有符号回绕差，不在动作停顿时另起计时器。
    pub(super) fn expired(&self, now: i32) -> bool {
        now.wrapping_sub(self.expires) >= 0
    }
}
impl Remote {
    /// 7050AF…7051AC 只向控制席显示，空仓引爆前保留零次框。
    pub(in crate::jobs::gunner::spitfire) fn gauge(
        &self,
        r: &CharacterRuntime,
        slot: impl FnOnce() -> i32,
    ) -> Option<CountedGauge> {
        let c = self.inventory.as_ref()?;
        if !IsMyControlObject(r) {
            return None;
        }
        const C4_ICON: i32 = 12;
        const HIGHLIGHT_MS: i32 = 10000;
        Some(CountedGauge {
            slot: slot(),
            icon: C4_ICON,
            elapsed: r
                .resources
                .now_ms
                .wrapping_sub(c.expires)
                .wrapping_add(c.duration),
            duration: c.duration,
            stock: c.load.getRemainLoadNumber(),
            highlight_ms: HIGHLIGHT_MS,
            fade: true,
            red: false,
        })
    }
}
