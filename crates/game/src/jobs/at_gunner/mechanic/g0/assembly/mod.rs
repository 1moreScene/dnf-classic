//! 96 只在旧机体已装入时可启动，锁定阶段经共享 G 系对象状态收拢。
use super::{
    CORONA, CharacterRuntime, Form, ObjectWorld, PlayerSkillEnvironment, object, object_mut,
};
use crate::global::object::GetPassiveObject;
use crate::passive_object::mechanic_gseries::{CORONA_MANAGER, THUNDER_MANAGER, RAPTOR_MANAGER, CORONA_TO_G0, TO_G0};

/// G-0 合体目标按主件选择，发出切换和检查切换结果使用同一状态。
fn assembly_state(manager:u32)->Option<u8> {
    match manager {
        CORONA_MANAGER => Some(CORONA_TO_G0),
        THUNDER_MANAGER | RAPTOR_MANAGER => Some(TO_G0),
        _=>None,
    }
}
use crate::global::skill::GetSkill;
use crate::{
    jobs::at_gunner::at_mechanic::{G0_ASSEMBLE_MS, g0_destination},
    skill::CoolTimeRequest,
};
use anyhow::Result;

use crate::jobs::gunner::Actions;

impl Actions {
    /// 726C34 和 713B7A 按创建者的三个主对象引用查找。已发射的弹或单独的子件不能启动 G-0。
    fn registered(&self, r: &CharacterRuntime, w: &ObjectWorld) -> Option<(u32, u8)> {
        let form = self.gseries.as_ref()?.active.as_ref()?;
        let manager = object(w, form.manager)?;
        if !GetPassiveObject(w, manager.definition.index, r.network_identity)
            .any(|o| o.id == form.manager)
        {
            return None;
        }
        let state=assembly_state(manager.definition.index)?;
        Some((form.manager, state))
    }

    /// 726C34 在使用技能前检查，不能消耗其他角色的机体。
    pub(in crate::jobs) fn can_start_g0(&self, r: &CharacterRuntime, w: &ObjectWorld) -> bool {
        self.registered(r, w).is_some()
    }

    /// 713B7A 命令只发给当前主对象，其子件通过 +238 在两端各切换一次。
    pub(in crate::jobs) fn assemble_gseries(
        &self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if let Some((id, state)) = self.registered(r, w)
            && let Some(manager) = object_mut(w, id)
        {
            manager.g_command(state, vec![], r.resources.now_ms)?;
        }
        Self::reset_g1(r, env)
    }

    /// 713BD9 → DF2844+750 → 4DB550 仅控制席以 0 覆盖冷却。56360A 只有 −1 才从表重算。
    fn reset_g1(r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment) -> Result<()> {
        let Some(skill) = GetSkill(&r.skills, CORONA) else {
            return Ok(());
        };
        r.skills.start_cool_time(
            CORONA,
            CoolTimeRequest {
                level: skill.level,
                multiplier: 1.,
                duration_override_ms: Some(0),
                now_ms: r.resources.now_ms,
            },
            Some(&mut env.owner()),
        )?;
        Ok(())
    }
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
        if assembly_state(manager.definition.index)!=Some(state) {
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
