//! 9459A1 先定位发包席的活动物件，按该实例的动作规则交付一次。
use super::super::{ObjectWorld, PassiveObject, factory::Class};
use anyhow::Result;
use dnf_protocol::peer::{ObjectMessage, passive_network};

impl ObjectWorld {
    /// 9459A1 拒绝错席、已移除与未知身份。罗刹用当前施放者的修正，其他对象沿用自身的来源。
    pub(crate) fn receive_instance(
        &mut self,
        seat: u8,
        message: ObjectMessage,
        now: i32,
        source: Option<crate::skill::SkillSource<'_>>,
    ) -> Result<bool> {
        let id = message.identity();
        if !self.remote || id[0] != passive_network(seat) {
            return Ok(false);
        }
        let Some(instance) = self
            .instances
            .iter()
            .find(|o| !o.dead && o.remote && o.peer_id == Some(id))
        else {
            return Ok(false);
        };
        match message {
            ObjectMessage::Destroy(_) => {
                self.receive_destroy(id)?;
                self.received_removals += 1;
            }
            ObjectMessage::State(p) => {
                let Some(receiver) = instance.state_receiver(&p, true) else {
                    return Ok(false);
                };
                self.receive_object_transition(&p, now, source, Some(receiver))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

use crate::global::object::IsMyControlObject;
use crate::jobs::player::PlayerCharacter;
use dnf_protocol::peer::SkillEffectData;

impl PlayerCharacter {
    /// 945CFC 按双标识和实例类型选择接收者。仅未认领返回 None，已认领的错误参数不能交给另一技能。
    pub fn receive_object_effect(
        &mut self,
        body: SkillEffectData<'_>,
        seat: u8,
        now: i32,
        apc: bool,
    ) -> Result<Option<bool>> {
        use super::super::{
            at_launcher::{GAUGE_EMPTY, GAUGE_FULL},
            exorcist_magic::SHIKIGAMI,
            mechanic_gseries::{CHARGE_EFFECT, ROTOR},
        };
        let (h, data) = body.parts();
        let id = h.identity;
        // 742C78、73EA0A、73EA26 也可以使用角色身份，其他同号角色通知仍由 945D8B 分派。
        if Some(id) == self.runtime.network_identity {
            return if Self::DEVICE_EFFECTS.contains(&h.skill) {
                self.receive_device_effect(body).map(Some)
            } else {
                Ok(None)
            };
        }
        let Some(o) = self.objects.instances.iter_mut().find(|o| {
            if apc {
                !o.dead && o.peer_id == Some(id)
            } else {
                o.network_identity() == Some(id)
            }
        }) else {
            return Ok(None);
        };
        let domain = id[0] == passive_network(seat);
        let controlled = !apc || !IsMyControlObject(&self.runtime);
        let index = o.definition.index;
        match (&o.definition.class, h.skill, data) {
            // D673D4 +2B0 → 658A90。首个目标随创建到达，随后只由风暴物件接收追加受体。
            (Class::CNTyphoonSub(_), PassiveObject::TYPHOON_TARGET, bytes) => {
                let Ok(target) = bytes.try_into() else { return Ok(Some(false)) };
                Ok(Some(domain && controlled && o.receive_typhoon(h.with_data(target))))
            }
            // 66FFD8 的旋翼和 22270 的蓄电同为无附加区，由对象身份区分。
            (Class::GSeries(_), CHARGE_EFFECT, []) if index == ROTOR && domain && controlled => {
                self.receive_gseries_charge(h, seat, now).map(Some)
            }
            (Class::CNAncientTrigger(_), GAUGE_EMPTY..=GAUGE_FULL, []) if domain && !o.dead => {
                self.receive_ancient_effect(h).map(Some)
            }
            (_, 0..=1, [b]) if domain && index == u32::from(SHIKIGAMI) => self
                .objects
                .receive_shikigami(h.with_data([*b]), now)
                .map(Some),
            (Class::CNSpearOfVictory, PassiveObject::SPEAR_TARGET, bytes)
                if bytes.len() == PassiveObject::SPEAR_TARGET_SIZE && (!apc || domain && controlled) =>
            {
                Ok(Some(o.receive_spear_target(h.with_data(bytes.try_into()?))))
            }
            (Class::CNExtruder(_), PassiveObject::EXTRUDER_TARGET, bytes)
                if bytes.len() == PassiveObject::EXTRUDER_TARGET_SIZE && (!apc || domain && controlled) =>
            {
                Ok(Some(
                    o.receive_extruder_target(h.with_data(bytes.try_into()?)),
                ))
            }
            // APC 对已登记的设备检查更宽，实际职业仍核对动作和 BYTE、WORD 两种计数。
            (Class::Device(_), _, _) if o.device_effect_source(body, apc) => {
                self.receive_device_effect(body).map(Some)
            }
            _ => Ok(None),
        }
    }
}
