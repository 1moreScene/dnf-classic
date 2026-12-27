//! 688280、688CA0 的技能参数保留在魔法师模块，受体处理与身体动态碰撞仍由副本统一完成。
use super::*;
use crate::combat::character_hit::HitCharacter;
use crate::jobs::player::PlayerCharacter;
use std::sync::Arc;

impl PlayerCharacter {
    /// 空决斗场由角色碰撞入口驱动，只有出现直击或身体时才需要收集受体引用。
    pub fn has_gravity_hits(&self) -> bool {
        self.mage.as_ref().is_some_and(|m| {
            !m.devices.falls.is_empty()
                || self
                    .objects
                    .instances
                    .iter()
                    .any(|o| !o.dead && matches!(o.definition.index, 23047 | 23048))
        })
    }

    /// 6884E3 在被抛者挂 A8，独立于身体物件的 17h 和角色收招。
    pub(crate) fn gravity_falls(
        &mut self,
    ) -> Option<&mut BTreeMap<[u16; 2], (bool, Vec<[u16; 2]>)>> {
        Some(&mut self.mage.as_mut()?.devices.falls)
    }

    /// 5D50A9 在受体控制席分配网络号，来源与伤害归属继续使用施术者。
    pub fn publish_gravity_landings(
        &mut self,
        pool: &mut ObjectWorld,
        seat: u8,
        out: &mut Vec<dnf_protocol::nudp::PeerMessage>,
    ) -> Result<()> {
        if self.runtime.controlling || self.mage.is_none() {
            return Ok(());
        }
        let n = self
            .objects
            .instances
            .iter()
            .rev()
            .take_while(|o| o.definition.index == 23049 && o.stationary_creation.is_some())
            .count();
        if n > 0 {
            self.objects
                .publish_from(seat, out, self.objects.instances.len() - n, Some(pool))?;
        }
        Ok(())
    }

    /// 只允许已经载入反重力的角色使用附加对象表。
    pub(crate) fn gravity_definition(&self, index: u16) -> Option<Arc<ObjectDefinition>> {
        Some(
            self.mage
                .as_ref()?
                .devices
                .templates
                .get(&index)?
                .definition
                .clone(),
        )
    }

    /// 68852F 身体碰撞取固定列四，5D5109 落地通过 562690 读普通零列。
    pub(crate) fn gravity_power(&mut self, index: u16) -> Result<i32> {
        let s = self
            .runtime
            .skills
            .skills
            .get(&103)
            .filter(|v| v.level > 0)
            .context("missing anti gravity")?;
        let m = &mut self.skill_environment.modifier;
        Ok(if index == 23048 {
            s.fixed_damage(4, Some(m))
        } else {
            s.level_data(0, s.level, Some(m))
        })
    }
}

impl crate::skill::SkillSource<'_> {
    /// 688D70 以 200000 为重量上界。两个端点按 43F720 先转单精度。
    pub(crate) fn gravity_launch(&mut self, weight: i32) -> Result<i32> {
        let s = self
            .skills
            .skills
            .get(&103)
            .filter(|s| s.level > 0)
            .context("missing anti gravity")?;
        let m = &mut *self.modifier;
        Ok(crate::numeric::truncate_i32(
            crate::random::interpolate_range(
                s.static_data(7, Some(m)) as f32,
                s.static_data(8, Some(m)) as f32,
                weight,
                200000,
            ),
        ))
    }
}

impl crate::passive_object::PassiveObject {
    /// 688CA0 从活动对象读取重量。两席记录命中，只有受体控制者送出优先级三的受击请求。
    pub(crate) fn gravity_character(
        &mut self,
        actor: &mut dyn HitCharacter,
        target: &mut dyn HitCharacter,
    ) -> Result<()> {
        if self.level == 0 || !crate::character::grab::Grab::can_grab(target, 1)? {
            return Ok(());
        }
        let t = target.runtime_mut();
        let Some(id) = t.network_identity else {
            return Ok(());
        };
        let lift = actor
            .skill_source()
            .gravity_launch(t.resources.attributes.weight)?;
        self.gravity_target(
            id,
            t.position(),
            t.resources.facing == MovementDirection::Right,
            t.resources.now_ms,
        )?;
        if t.controlling {
            t.queue.request(
                CharacterState::Damage,
                vec![4, 0, 0, 0, lift],
                3,
                true,
                false,
            );
        }
        Ok(())
    }
}
