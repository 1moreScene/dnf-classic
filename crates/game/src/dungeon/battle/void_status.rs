//! 5F54AA → 4BFA06 的攻击方 0E 走 943F99 安装，复核实际武器、命中对象和原表数值。
use crate::global::object::IsMyControlObject;
use super::*;
use crate::{character::active_status::ActiveStatus, passive_object::PassiveObject};
use dnf_protocol::peer::ActiveStatusPacket;

impl Battle {
    /// 按来源席位核对玩家或 APC。普通由受体发送的异常仍交原入口处理。
    pub fn receive_void_status<'a>(
        &'a mut self,
        sender: u16,
        p: &ActiveStatusPacket,
        actors: impl Iterator<Item = &'a mut PlayerCharacter>,
    ) -> Result<Option<bool>> {
        if p.status != ActiveStatus::Curse as u8
            || p.parent.is_some()
            || sender == self.local_actor()
        {
            return Ok(None);
        }
        let Some(identity) = p.source else {
            return Ok(None);
        };
        if p.target == identity
            || (identity != [0x111, sender]
                && !self.apcs.iter().any(|a| {
                    !a.acknowledged && a.master == Some(sender) && a.identity() == identity
                }))
        {
            return Ok(None);
        }
        let mut participants = actors
            .chain(
                self.apcs
                    .iter_mut()
                    .filter(|a| !a.acknowledged)
                    .map(|a| &mut a.player),
            )
            .collect::<Vec<_>>();
        let victim = participants
            .iter()
            .position(|p2| p2.runtime.network_identity == Some(p.target));
        let flags = victim.map_or(MONSTER, |i| participants[i].runtime.queue.object_flags);
        let Some(actor) = participants
            .iter_mut()
            .find(|a| a.runtime.network_identity == Some(identity) && !IsMyControlObject(&a.runtime))
        else {
            return Ok(None);
        };
        if actor.runtime.resources.worn_ids[9] != 0x8369 {
            return Ok(None);
        }
        let (source, slot) = PassiveObject::void_status(&actor.runtime, flags)?;
        if source.packet(p.target, &slot) != *p
            || !actor
                .objects
                .instances
                .iter_mut()
                .any(|o| o.accept_void_status(p.target))
        {
            return Ok(None);
        }
        if let Some(index) = victim {
            return Ok(Some(
                participants[index]
                    .runtime
                    .install_status_packet(p, source)?,
            ));
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.target && m.active() && m.hp > 0 && !m.acknowledged)
        else {
            return Ok(Some(false));
        };
        let res = &actor.runtime.resources;
        Ok(Some(m.monster_statuses(&res.statuses).set_monster(
            ActiveStatus::Curse,
            &slot,
            source,
            res.now_ms,
        )?))
    }
}
