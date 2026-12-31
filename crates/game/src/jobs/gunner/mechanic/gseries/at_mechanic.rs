//! 96 只在旧机体已装入时可启动，锁定阶段经共享 G 系对象状态收拢。
use crate::global::object::{GetPassiveObject, IsMyControlObject};
use crate::global::skill::GetSkill;
use super::{CORONA, Form, ObjectWorld, PlayerCharacter, object, object_mut};
use crate::{
    jobs::at_gunner::at_mechanic_gseries::{G0_ASSEMBLE_MS, g0_destination},
    skill::CoolTimeRequest,
};
use anyhow::Result;

/// 726C34 和 713B7A 按创建者的三个主对象引用查找。已发射的弹或单独的子件不能启动 G-0。
fn registered(p: &PlayerCharacter) -> Option<(u32, u8)> {
    let form = p.gunner_actions.gseries.as_ref()?.active.as_ref()?;
    let manager = object(&p.objects, form.manager)?;
    if !GetPassiveObject(
        &p.objects,
        manager.definition.index,
        p.runtime.network_identity,
    )
    .any(|o| o.id == form.manager)
    {
        return None;
    }
    let state = match manager.definition.index {
        22247 => 9,
        22249 | 22251 => 8,
        _ => return None,
    };
    Some((form.manager, state))
}

/// 726C34 在使用技能前检查，不能消耗其他角色的机体。
pub(crate) fn can_start_g0(p: &PlayerCharacter) -> bool {
    registered(p).is_some()
}

/// 713B7A 控制席只通知主对象，子件经主对象的 +238 在两端各切换一次。
pub(crate) fn start_g0(p: &mut PlayerCharacter) -> Result<()> {
    if !IsMyControlObject(&p.runtime) {
        return Ok(());
    }
    if let Some((id, state)) = registered(p)
        && let Some(manager) = object_mut(&mut p.objects, id)
    {
        manager.g_command(state, vec![], p.runtime.resources.now_ms)?;
    }
    reset_g1(p)
}

/// 713BD9 → DF2844+750 → 4DB550 仅控制席以 0 覆盖冷却。56360A 只有 −1 才从表重算。
fn reset_g1(p: &mut PlayerCharacter) -> Result<()> {
    let Some(skill) = GetSkill(&p.runtime.skills, CORONA) else {
        return Ok(());
    };
    p.runtime.skills.start_cool_time(
        CORONA,
        CoolTimeRequest {
            level: skill.level,
            multiplier: 1.,
            duration_override_ms: Some(0),
            now_ms: p.runtime.resources.now_ms,
        },
        Some(&mut p.skill_environment.owner()),
    )?;
    Ok(())
}

impl Form {
    /// 66ECE3、670036、67192D 接管期间停止改装、射击和追踪。到达终点只注销原对象，不创建下个形态。
    pub(super) fn g0_assembly(
        &mut self,
        w: &mut ObjectWorld,
        pos: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(manager) = object_mut(w, self.manager) else {
            return Ok(None);
        };
        let (state, _, start) = manager.g_phase();
        if !matches!(
            (manager.definition.index, state),
            (22247, 9) | (22249 | 22251, 8)
        ) {
            return Ok(None);
        }
        self.joint = false;
        self.changing = None;
        let target = g0_destination(pos, right);
        if self.skill == CORONA {
            manager.g0_retract(target, now)?;
        } else {
            // 66F503、670D20 保留管理者收到 05h 的原时刻。子件不再发送独立的 05h。
            for &id in &self.children {
                if let Some(child) = object_mut(w, id) {
                    if child.g_phase().0 != state {
                        child.g_state(state, &[], start)?;
                    }
                    child.g0_retract(target, now)?;
                }
            }
        }
        Ok(Some(now.wrapping_sub(start) >= G0_ASSEMBLE_MS))
    }
}
