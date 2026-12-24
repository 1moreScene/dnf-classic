//! 怪物 ACT 的被动对象选择及 AED095 的跨对象行为。触发条件和行为号均由 PVF 决定。
use super::*;
use crate::action::{Candidate, Command, Key};
use std::borrow::Cow;

/// AFE35E 的房间对象包含脱离死亡怪物后仍留场的被动对象。只为查询这类对象的动作补全候选。
pub(super) fn queries_passive(doc: &dnf_pvf::action::ActionDocument) -> bool {
    doc.triggers.iter().any(|group| {
        group
            .windows(2)
            .any(|pair| pair[0].tag == "[WHICH]" && pair[1].tag == "[PASSIVE]")
    })
}

impl PartyFrame<'_> {
    /// 不同怪物的 ObjectWorld 可拥有相同本地编号。选择时以来源身份区分，投递时复核实际网络号。
    pub(super) fn passive_scene<'a>(
        &self,
        original: &'a [Candidate],
        me: &Monster,
    ) -> Cow<'a, [Candidate]> {
        let mut scene = Cow::Borrowed(original);
        if !me.attack_body().queries_passive {
            return scene;
        }
        for m in self
            .before
            .iter()
            .chain(std::iter::once(me))
            .chain(self.after)
        {
            for o in &m.objects.instances {
                if o.dead || o.peer_id.is_none() || original.iter().any(|a| a.network == o.peer_id)
                {
                    continue;
                }
                scene.to_mut().push(o.candidate_in(m.identity()));
            }
        }
        scene
    }
}

impl Battle {
    /// AED095 取目标当前 ACT，AFD461 在目标处检查控制权。由目标的队列发可靠 33，触发器号 FFFF。
    pub(super) fn advance_revival_actors(&mut self, now: i32) -> Result<()> {
        let mut requests = vec![];
        for m in &mut self.monsters {
            m.objects.directed.retain(|(origin, target, cmd)| {
                if matches!(origin.key, Key::Monster(_))
                    && matches!(target.key, Key::Passive(..))
                    && matches!(cmd, Command::SendBehavior(_))
                    && let Some(id) = target.network
                {
                    if id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK {
                        self.summons.map_behaviors.push((id, cmd.clone()));
                    } else {
                        requests.push((id, cmd.clone()));
                    }
                    return false;
                }
                true
            });
        }
        for (id, command) in requests {
            for target in &mut self.monsters {
                let world = &mut target.objects;
                if let Some(obj) = world
                    .instances
                    .iter()
                    .find(|o| !o.dead && o.peer_id == Some(id))
                {
                    world.apply_to_object(obj.candidate().key, command, now)?;
                    break;
                }
            }
        }
        Ok(())
    }
}
