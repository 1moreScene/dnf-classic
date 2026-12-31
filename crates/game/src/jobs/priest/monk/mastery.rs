//! 77977F、7798D3、756F20 与 75DA40。区分属性附加、单次攻击副本和临时保护。
use crate::global::animation::{GetCurrentAnimation, GetCustomAni, GetFrameStartTime};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCustomDamageType};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::combat::{character_hit::DefenseHit, defense_response::DefenseResponse};

/// 7798D3 以 11 类追加移动速度，重算时替换而非累计。
pub(in crate::jobs) fn technical(r: &mut CharacterRuntime, m: &mut SkillModifierChain) {
    let Some(skill) = GetSkill(&r.skills, 14).filter(|s| s.level > 0) else {
        r.common_skills.linked_changes.remove(&14);
        return;
    };
    let value = GetLevelData(skill, 0, skill.level, Some(m)) as f32;
    let row = crate::global::status::CreateChangeStatus(11, false, value);
    // 779995 的 +50 是重新挂接，已有缓存也要从旧位置移到末尾。
    r.common_skills.linked_changes.insert(14, vec![row]);
}

/// 75BC00 先按实际动作槽匹配 DE3D04，再读主体已经过的动画时间。11 项包含祈祷和反击两项。
fn quick_parry(r: &CharacterRuntime, v: &mut Values<'_>) -> Option<(i32, i32)> {
    if v.level(42) <= 0 {
        return None;
    }
    let current = GetCurrentAnimation(&r.resources.motions)?.0;
    let index = [15, 10, 17, 20, 18, 19, 21, 50, 48, 40, 39]
        .iter()
        .position(|&slot| {
            GetCustomAni(&r.resources.motions, slot)
                == Some(current)
        })?;
    Some((v.value(42, 0), v.value(42, index as i32 + 1)))
}

impl Monk {
    /// 756F20 以起始帧累计时间加上按动作速度折算的持续时间。75A6E5 的右边界不包含在内。
    pub(super) fn protect(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        install: bool,
    ) -> Result<()> {
        let Some((_, body)) = GetCurrentAnimation(&r.resources.motions) else {
            return Ok(());
        };
        let mut v = Values {
            skills: &r.skills,
            modifier: m,
        };
        let lucky = GetState(&r.action).job::<State>() == Some(State::LuckyStraight);
        if !lucky && (install || self.skill == 30) {
            r.skill_effects.quick_parry = quick_parry(r, &mut v);
        }
        let slot = match (lucky, self.skill) {
            (true, _) => Some((0, 4, 0)),
            (_, 57) => Some((1, 5, 1)),
            (_, 33) => Some((2, 6, 2)),
            (_, 75) => Some((3, 7 + self.hit as i32, 3 + self.hit as i32)),
            _ => None,
        };
        let mut protect = false;
        let mut critical = None;
        if let Some((mastery, column, level)) = slot
            && v.level(18) > 0
        {
            if install {
                critical = Some(v.value(18, 6 + mastery) as f32 * 0.1);
            }
            if v.learned(18, mastery) {
                let start = GetFrameStartTime(body, v.data(18, column));
                let duration = crate::numeric::truncate_i32(
                    f64::from(v.value(18, level)) * 100. / f64::from(body.speed_percent),
                );
                let elapsed = body.frame_start_ms.wrapping_add(body.frame_elapsed_ms());
                protect = elapsed >= start && elapsed < start + duration;
            }
        }
        if let Some(value) = critical {
            r.resources.motions.attack.critical_hit += value;
        }
        if self.skill == 30 && self.phase == 1 {
            protect = !self.manual || v.data(30, 3) == 1;
        }
        if self.skill == 78 && self.phase == 0 {
            protect = v.data(78, 10) == 1;
        }
        if protect != self.armor {
            SetCustomDamageType(
                &mut r.resources.motions,
                protect.then_some(1),
                r.resources.now_ms,
            )?;
            self.armor = protect;
        }
        Ok(())
    }

    /// 75DA40、757410 用同一击的方向与伤害资格启动反击。状态请求只由受击者控制端生成。
    pub(in crate::jobs) fn before_hit(&mut self, r: &mut CharacterRuntime, hit: DefenseHit<'_>) {
        self.counter = false;
        if self.skill != 30
            || self.phase != 0
            || hit.stuck
            || hit.direction != GetOppositeDirection(GetDirection(&r.resources))
            || !hit.attack.has_damage() && hit.attack.damage_reaction == 0
        {
            return;
        }
        self.counter = true;
        AddSetStatePacketActiveObject(
            &mut r.queue,
            GetState(&r.action),
            vec![1, 0],
            1,
            r.controlling,
        );
    }
    /// 757458 对剩余伤害乘比例，保留先前效果的更高保护类别。
    pub(in crate::jobs) fn defend(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        base: &mut DefenseResponse,
    ) {
        if self.counter && self.skill == 30 && self.phase == 0 && base.kind != 3 {
            let s = &r.skills.skills[&30];
            base.damage_percent =
                base.damage_percent * (100 - GetLevelData(s, 1, s.level, Some(m))) / 100;
            base.kind = 2;
        }
    }
    /// 受击尾回调撤销本击标志，下一击需重新检查方向。
    pub(in crate::jobs) fn after_hit(&mut self) {
        self.counter = false;
    }
}

impl Monk {
    /// 75B4AA 的 +23C 已由角色、怪物共同过滤。高度门槛取接触时修正，倍率取发动时缓存。
    pub(in crate::jobs) fn damage_pose(
        &self,
        r: &CharacterRuntime,
        mut chain: &SkillModifierChain,
        attack: &mut crate::attack::AttackInfo,
        z: i32,
    ) {
        if self.skill == 76
            && GetState(&r.action).job::<State>() == Some(State::DivineCrush)
            && z <= GetIntData(&r.skills.skills[&76], 1, Some(&mut chain))
        {
            SetCurrentAttackBonusRate(attack, self.crush_bonus);
        }
    }
}
