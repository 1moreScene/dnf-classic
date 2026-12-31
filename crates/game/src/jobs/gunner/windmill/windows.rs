//! 技能八仅开放两个原技能三窗口：滑铲命中后的限时窗口，以及倒地恢复末段。
use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, GetCurrentAnimation, GetFrameStartTime,
};
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetSkill};
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::character::{skill_availability::{SkillAvailabilityAccess,BasicCommand},
    state::DamagePhase};

#[derive(Default)]
pub(super) struct Windows {
    dash:Option<i32>,
    recovery:Option<i32>,
}

impl Windows {
    /// 721394 在滑铲严格超过期限时关闭；7213E7 的恢复窗口在等号时开放。
    fn update(&mut self,state:CharacterState,phase:DamagePhase,can_recover:bool,
        enabled:bool,now:i32)->Option<bool> {
        if state==CharacterState::DashAttack && self.dash.is_some_and(|end|now>end) {
            self.dash=None;return Some(false);
        }
        if state==CharacterState::Damage && phase==DamagePhase::Recovery {
            if can_recover {
                if self.recovery.is_some_and(|start|now>=start) {
                    self.recovery=None;return Some(true);
                }
            } else if enabled {return Some(false);}
        }
        None
    }

    /// 5619D0 和 +2304 同时作用于实际技能命令与普攻命令，保留原命令的锁存历史。
    fn enable(r:&mut CharacterRuntime,enabled:bool)->Result<()> {
        let mut access = r.availability_access(None);
        access.set_optional_skill_enabled(3,enabled)?;
        access.set_basic_enabled(BasicCommand::Attack,enabled)
    }

    /// 70A43D 位于原攻击回调的 STUCK 分支之外；只有控制端滑铲命中且已学八才开放。
    pub(super) fn hit(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if IsMyControlObject(r)
            && GetState(&r.action) == CharacterState::DashAttack
            && let Some(skill) = GetSkill(&r.skills, 8).filter(|s| s.level > 0)
        {
            self.dash = Some(
                r.resources
                    .now_ms
                    .wrapping_add(GetIntData(skill, 1, Some(modifier))),
            );
            Self::enable(r, true)?;
        }
        Ok(())
    }

    /// 71773F 在恢复子阶段入口取剩余 ANI 时长减静态零，不按怪物编号或倒地固定毫秒数触发。
    pub(super) fn enter(&mut self, r: &CharacterRuntime, modifier: &mut SkillModifierChain) {
        if GetState(&r.action) != CharacterState::DashAttack {
            self.dash = None;
        }
        self.recovery = None;
        if GetState(&r.action) == CharacterState::Damage
            && crate::global::state::GetDownState(&r.action) == DamagePhase::Recovery
            && let Some(skill) = GetSkill(&r.skills, 8).filter(|s| s.level > 0)
            && let Some((_, clock)) = GetCurrentAnimation(&r.resources.motions)
        {
            let frame = GetAnimationFrameIndex(clock).map_or(0, |n| n as i32);
            let remaining = GetFrameStartTime(clock, GetAniFrameNumber(clock) as i32)
                .wrapping_sub(GetFrameStartTime(clock, frame))
                .wrapping_sub(clock.frame_elapsed_ms());
            self.recovery = Some(
                r.resources
                    .now_ms
                    .wrapping_add(remaining)
                    .wrapping_sub(GetIntData(skill, 0, Some(modifier))),
            );
        }
    }

    /// 公共命令取样前更新允许位；死亡、睡眠和眩晕对应 7A6B50 原恢复门。
    pub(super) fn advance(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        if !IsMyControlObject(r) {
            return Ok(());
        }
        use crate::character::active_status::ActiveStatus;
        let can_recover = !r.hp.dead
            && !IsValidActiveStatus(r, ActiveStatus::Sleep)
            && !IsValidActiveStatus(r, ActiveStatus::Stun);
        let enabled = GetSkill(&r.skills, 3).is_some_and(|s| s.IsCommandEnable());
        if let Some(enabled) = self.update(
            GetState(&r.action),
            crate::global::state::GetDownState(&r.action),
            can_recover,
            enabled,
            r.resources.now_ms,
        ) {
            Self::enable(r, enabled)?;
        }
        Ok(())
    }
}

/// 原指令对照同时覆盖 4/12、恢复子阶段、禁止恢复、已有允许位和两侧等号。
#[cfg(test)]
#[test]
fn noirpera_apc_windmill_windows_native()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/gunner-melee.json"))?)?;
    for row in evidence["windmill_windows"].as_array().unwrap() {
        let deadline=row["deadline"].as_i64().unwrap() as i32;
        let mut windows=Windows {dash:(deadline!=-1).then_some(deadline),recovery:(deadline!=-1).then_some(deadline)};
        let change=windows.update(CharacterState::from_native(row["state"].as_i64().unwrap() as i32),
            DamagePhase::from_native(row["phase"].as_i64().unwrap() as i32),row["can_recover"].as_bool().unwrap(),
            row["enabled"].as_bool().unwrap(),row["now"].as_i64().unwrap() as i32);
        assert_eq!(change.into_iter().collect::<Vec<_>>(),row["changes"].as_array().unwrap().iter().map(|v|v.as_bool().unwrap()).collect::<Vec<_>>(),"{row:?}");
        assert_eq!(windows.dash.unwrap_or(-1),row["dash_deadline"].as_i64().unwrap() as i32,"{row:?}");
        assert_eq!(windows.recovery.unwrap_or(-1),row["recovery_deadline"].as_i64().unwrap() as i32,"{row:?}");
    }
    Ok(())
}
