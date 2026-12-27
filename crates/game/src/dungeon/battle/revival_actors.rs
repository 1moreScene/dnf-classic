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
        let scene = Cow::Borrowed(original);
        if !me.attack_body().queries_passive {
            return scene;
        }
        with_passive_objects(scene, self
            .before
            .iter()
            .chain(std::iter::once(me))
            .chain(self.after))
    }
}

/// AFE35E 的 PASSIVE 选择与 946928 接收行为共用房间中在场的怪物物件，按网络身份去重。
pub(super) fn with_passive_objects<'a, 'b>(
    mut scene: Cow<'a, [Candidate]>,
    monsters: impl IntoIterator<Item = &'b Monster>,
) -> Cow<'a, [Candidate]> {
    let original = scene.len();
    for m in monsters {
        for o in &m.objects.instances {
            if o.dead || o.peer_id.is_none() || scene[..original].iter().any(|a| a.network == o.peer_id) {
                continue;
            }
            scene.to_mut().push(o.candidate_in(m.identity()));
        }
    }
    scene
}

impl Battle {
    /// AED095 取目标当前 ACT，AFD461 在目标处检查控制权。由目标的队列发可靠 33，触发器号 FFFF。
    pub(super) fn advance_revival_actors(&mut self, now: i32) -> Result<()> {
        let mut requests = vec![];
        for m in &mut self.monsters {
            m.objects.directed.retain(|(origin, target, cmd)| {
                if matches!(origin.key, Key::Monster(_) | Key::Passive(..))
                    && matches!(target.key, Key::Passive(..))
                    && matches!(cmd, Command::SendBehavior(_))
                    && let Some(id) = target.network
                {
                    if id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK {
                        self.summons.map_behaviors.push((id, cmd.clone()));
                    } else if !matches!(target.key, Key::Passive(Some([0x111, _]), _))
                        && matches!(origin.key, Key::Passive(..))
                    {
                        // 本地表内转发由 ObjectWorld 处理，其他表的来源不能借用怪物身份。
                        return true;
                    } else {
                        requests.push((id, cmd.clone()));
                    }
                    return false;
                }
                true
            });
        }
        for (id, command) in requests {
            // 角色所属物件（含 APC 的 KEY 创建）沿所属表执行，核对实例和控制者后由该物件发 33。
            if let Some((world, key)) = self.apcs.iter_mut().find_map(|a| {
                let world = &mut a.player.objects;
                let key = world.instances.iter().find(|o| !o.dead && o.peer_id == Some(id))?.candidate().key;
                Some((world, key))
            }) {
                world.apply_to_object(key, command, now)?;
                continue;
            }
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
