//! 雷环休斯。7FD170 先构造龙人，再设置状态评分与力量基准。
use dnf_pvf::equipment::change_status as stat;
use crate::global::object::IsMyControlObject;
use crate::global::status::{IsValidActiveStatus, ReleaseActiveStatus};
use super::*;
use crate::character::active_status::ActiveStatus;

pub(super) const THUNDER: (u16, i32, i16) = (30071, 10, 100);
const POSITIVE: [ActiveStatus; 3] = [
    ActiveStatus::Haste,
    ActiveStatus::Bless,
    ActiveStatus::Element,
];

impl Monster {
    /// 7FD480 对每个可见敌人的十八槽依次抽取。首个成功只跳过当前敌人的剩余槽。
    pub(super) fn sius_thunder(
        &mut self,
        targets: Vec<([i32; 3], u32)>,
        mut roll: impl FnMut() -> u32,
    ) {
        for ([x, y, _], mask) in targets {
            if (0..ActiveStatus::ALL.len()).any(|i| mask & (1 << i) != 0 && roll() % 100 < 1) {
                self.native
                    .markers
                    .push([x + (roll() % 50) as i32 - 25, y + (roll() % 50) as i32 - 25]);
            }
        }
    }

    /// 7FD6C8 只比较增长前的力量，单次攻击同时解除两种效果也只增加一次。
    fn sius_absorb(&mut self, buff: bool, status: bool) {
        if buff {
            self.request_speech(24, Some(0), false);
        }
        if !buff && !status {
            return;
        }
        let base = self.data.attacker.strength;
        let rate = self.native_multipliers.get(&stat::STRENGTH).copied().unwrap_or(1.);
        if (base * rate).trunc() < base * 2. {
            self.set_native_attribute_multiplier(stat::STRENGTH, rate + 0.1);
        }
    }

    /// 7FD610 先结束首个可驱散附加，再按 523C10 返回 17 的顺序解除一个状态。
    /// 返回真时，7FD941 转入基类前已完成力量调整，同一帧后续受体都必须重读攻击属性。
    pub(super) fn sius_contact(&mut self, target: &mut PlayerCharacter) -> Result<bool> {
        if self.info.monster_index != 50007 {
            return Ok(false);
        }
        let runtime = &mut target.runtime;
        let buff = runtime
            .common_skills
            .remove_one_dispellable(&mut runtime.resources.enchantments);
        if buff {
            target.flush_dispel()?;
        }
        let status = POSITIVE
            .into_iter()
            .find(|&k| IsValidActiveStatus(&target.runtime, k));
        if let Some(kind) = status {
            let notify = IsMyControlObject(&target.runtime);
            ReleaseActiveStatus(&mut target.runtime, kind, notify)?;
        }
        self.sius_absorb(buff, status.is_some());
        Ok(true)
    }

    /// 混乱和召唤物可使怪物成为受体。只有受体控制席发布 0E 解除。
    /// 返回真时，本体攻击不能沿用派发前缓存的力量。
    pub(super) fn sius_monster(
        &mut self,
        target: &mut Monster,
        controller: bool,
        now: i32,
    ) -> Result<bool> {
        if self.info.monster_index != 50007 {
            return Ok(false);
        }
        let buff = target.remove_one_dispellable();
        let id = target.identity();
        let mut status = false;
        if let Some(states) = target.statuses.as_mut()
            && let Some(kind) = POSITIVE.into_iter().find(|&k| states.has(k))
        {
            let source = self.status_source();
            status = if controller {
                states.request_monster_status(id, kind, &Default::default(), source, now)?
            } else {
                states.set_monster(kind, &Default::default(), source, now)?
            };
        }
        self.sius_absorb(buff, status);
        Ok(true)
    }
}
