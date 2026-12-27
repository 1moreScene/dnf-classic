//! 项目 TLS 扩展只给 06 增加确认。该对象随后产生的状态必须排在确认之后，其他对象仍可立即发送。
use super::*;
use crate::nudp::PeerMessage;
use std::collections::{BTreeSet, VecDeque};

#[derive(Default)]
pub(crate) struct Assignments {
    waiting: VecDeque<Transfer>,
    pub(crate) ready: Vec<PeerMessage>,
}

struct Transfer {
    packet: PeerMessage,
    following: Vec<PeerMessage>,
    /// 15h、16h 尚未发布的身份。直到原委派确认或撤销，子对象的后续报文都须排在创建之后。
    created: BTreeSet<[u8; 4]>,
    /// 临时等待受体的行为或攻击只约束来源的注销，不接管来源的其他通知。
    removals: BTreeSet<[u8; 4]>,
    /// 同批 33h 后紧接的 34h 只有受体，没有来源。
    commands: Vec<[u8; 4]>,
}

impl Transfer {
    /// 06 的接管对象与该次委派尚未广播的新实例使用各自的双标识。
    fn holds(&self, id: &[u8]) -> bool {
        self.packet.body.starts_with(id) || self.created.contains(id)
    }
}

/// 51CC50 以网络域和对象号查表。保留两个小端字，直接与 06、17 等正文中的原始标识比较。
fn wire_id([network, uid]: [u16; 2]) -> [u8; 4] {
    let [a, b] = network.to_le_bytes();
    let [c, d] = uid.to_le_bytes();
    [a, b, c, d]
}

impl Assignments {
    /// 33h 的受体只关联紧随的 34h，不能影响此后另一次独立命令。
    fn end_behavior(&mut self) {
        for t in &mut self.waiting {
            t.commands.clear();
        }
    }

    /// 连接内的确认与提交顺序一致。同对象再次换主时，其后产生的包跟随最近一次提交。
    pub(crate) fn submit(&mut self, packet: PeerMessage) {
        self.end_behavior();
        self.waiting.push_back(Transfer {
            packet,
            following: Vec::new(),
            created: BTreeSet::new(),
            removals: BTreeSet::new(),
            commands: Vec::new(),
        });
    }

    /// 04、05、09、0C、0D、13、17、20、30、33 以来源开头，34 以受体开头。创建先写一字节频道标志。
    pub(crate) fn outbound(&mut self, p: PeerMessage) -> Option<PeerMessage> {
        if self.waiting.is_empty() {
            return Some(p);
        }
        let command = (p.kind, p.opcode) == (2, SEND_MESSAGE);
        if !command {
            self.end_behavior();
        }
        // 同一份 22 可能跨越多个待确认的 06，只延迟其中尚未交接的行。
        if (p.kind, p.opcode) == (2, MONSTER_AI_CONDITION) {
            let mut rows = MonsterAICondition::decode_body(&p.body).ok()?;
            rows.retain(|r| {
                if let Some(t) = self
                    .waiting
                    .iter_mut()
                    .rev()
                    .find(|t| t.holds(&wire_id(r.object)))
                {
                    t.following
                        .extend(MonsterAICondition::messages(std::slice::from_ref(r)));
                    false
                } else {
                    true
                }
            });
            return MonsterAICondition::messages(&rows).next();
        }
        let source = match (p.kind, p.opcode) {
            (1, MOTION | SET_HP | SET_MP)
            | (
                2,
                SET_STATE | SET_PARTICLE | HIT | DESTROY_OBJECT | MONSTER_TARGET | MONSTER_ARMOR,
            )
            | (1 | 2, DO_BEHAVIOR)
            | (2, SEND_MESSAGE) => p.body.get(..4),
            (2, CREATE_PASSIVE_OBJECT | SUMMON_MONSTER) => p.body.get(1..5),
            _ => None,
        };
        let Some(id) = source.and_then(|id| <[u8; 4]>::try_from(id).ok()) else {
            return Some(p);
        };
        // 944CEE、945597 分别注册物件或逐行登记召唤怪。9459A1 查新标识，不再携带创建者。
        let created: Vec<_> = match (p.kind, p.opcode) {
            (2,CREATE_PASSIVE_OBJECT) if PassiveObjectHeader::count(&p.body).is_ok_and(|n|n>1) =>
                PassiveObjectPacket::<ParticleMovement>::decode_burst(&p.body).into_iter()
                    .flatten().map(|o|wire_id(o.identity)).collect(),
            (2, CREATE_PASSIVE_OBJECT) => PassiveObjectHeader::decode(&p.body)
                .ok()
                .map(|h| wire_id(h.identity))
                .into_iter()
                .collect(),
            (2, SUMMON_MONSTER) => SummonPacket::decode_body(&p.body)
                .ok()
                .into_iter()
                .flat_map(|batch| batch.monsters)
                .map(|m| wire_id(m.identity))
                .collect(),
            _ => Vec::new(),
        };
        // 944433 还需查到受击者。943037 查不到新目标时会清空选敌，不能领先于创建。
        let target = if matches!((p.kind, p.opcode), (2, HIT | MONSTER_TARGET)) {
            p.body.get(4..8)
        } else {
            None
        };
        // 946928 会按列表查找每个受体。943177 只携带受体和控制角色，无法从 34h 反查 33h 来源。
        let behavior = if matches!((p.kind, p.opcode), (1 | 2, DO_BEHAVIOR)) {
            BehaviorPacket::decode_body(&p.body).ok()
        } else {
            None
        };
        let removal = (p.kind, p.opcode) == (2, DESTROY_OBJECT);
        if let Some(t) = self.waiting.iter_mut().rev().find(|t| {
            t.holds(&id)
                || target.is_some_and(|target| t.created.contains(target))
                || behavior.as_ref().is_some_and(|b| {
                    b.targets.iter().any(|&r| t.created.contains(&wire_id(r)))
                })
                || (command && t.commands.contains(&id))
                || (removal && t.removals.contains(&id))
                // 旧 17 仍在排队时，同一席位重用编号的 15 也不能超前。
                || created.iter().any(|new| t.created.contains(new))
        }) {
            if ((2, HIT) == (p.kind, p.opcode) || behavior.is_some()) && !t.holds(&id) {
                t.removals.insert(id);
            }
            if let Some(b) = behavior {
                t.commands.extend(b.targets.into_iter().map(wire_id));
            }
            t.created.extend(created);
            t.following.push(p);
            return None;
        }
        Some(p)
    }

    /// 取消委派时丢弃未创建的受体及对它的命中。外部来源仍要注销，重新核对它自身是否还在交接。
    fn reject(&mut self, t: Transfer) {
        for p in t.following {
            if (p.kind, p.opcode) == (2, DESTROY_OBJECT)
                && t.removals.contains(p.body.as_slice())
                && let Some(p) = self.outbound(p)
            {
                self.ready.push(p);
            }
        }
    }

    /// 只释放实际提交过的原包。拒绝的旧提交不补发，晚到或重复的确认无副作用。
    pub(crate) fn confirm(&mut self, body: &[u8]) {
        if let Some(index) = self.waiting.iter().position(|t| t.packet.body == body) {
            for _ in 0..index {
                let stale = self.waiting.pop_front().unwrap();
                self.reject(stale);
            }
            let mut t = self.waiting.pop_front().unwrap();
            self.ready.push(t.packet);
            self.ready.append(&mut t.following);
        }
    }

    /// 频道确认死亡后丢弃相同地图行被拒绝的迟到委派，不影响同号召唤物。
    pub(crate) fn died(&mut self, uid: u16) {
        let key = wire_id([0x211, uid]);
        while let Some(index) = self
            .waiting
            .iter()
            .position(|t| t.packet.body.starts_with(&key))
        {
            let stale = self.waiting.remove(index).unwrap();
            self.reject(stale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod spine;

    /// 多对象 22h 只延后等待频道确认的 06 目标，确认后按原次序恢复。
    #[test]
    fn breakable_monster_condition_order() -> Result<()> {
        let mut pending = Assignments::default();
        let object = [0x211, 10000];
        let master = ObjectMessage::SetMaster { object, actor: 22 }.message()?;
        pending.submit(master.clone());
        let first = MonsterAICondition {
            object,
            hp: 0,
            allies: 1,
        };
        let second = MonsterAICondition {
            object: [0x211, 10001],
            hp: 2,
            allies: 2,
        };
        let packet = MonsterAICondition::messages(&[first, second])
            .next()
            .unwrap();
        for n in 0..packet.body.len() {
            assert!(MonsterAICondition::decode_body(&packet.body[..n]).is_err());
        }
        let mut invalid = packet.body.clone();
        invalid[5] = 3;
        assert!(MonsterAICondition::decode_body(&invalid).is_err());
        invalid = packet.body.clone();
        invalid.push(0);
        assert!(MonsterAICondition::decode_body(&invalid).is_err());
        let now = pending.outbound(packet).unwrap();
        assert_eq!(MonsterAICondition::decode_body(&now.body)?, [second]);
        pending.confirm(&master.body);
        assert_eq!(pending.ready[0], master);
        assert_eq!(
            MonsterAICondition::decode_body(&pending.ready[1].body)?,
            [first]
        );
        Ok(())
    }

    /// 模拟两次交接、同号不同域和拒绝后恢复。确认前禁止发布本机刚接管对象的动作与销毁。
    #[test]
    fn confirm_before_baseline() -> Result<()> {
        let mut q = Assignments::default();
        let object = [passive_network(0), 10000];
        let stale = ObjectMessage::SetMaster {
            object: [0x211, 10000],
            actor: 22,
        }
        .message()?;
        let give = ObjectMessage::SetMaster { object, actor: 22 }.message()?;
        let take = ObjectMessage::SetMaster { object, actor: 11 }.message()?;
        let end = ObjectMessage::Destroy(object).message()?;
        q.submit(stale);
        q.submit(give.clone());
        q.died(10000);
        q.submit(take.clone());
        assert!(q.outbound(end.clone()).is_none());
        assert!(
            q.outbound(ObjectMessage::Destroy([0xf001, 10000]).message()?)
                .is_some()
        );
        q.confirm(&give.body);
        q.confirm(&give.body);
        assert_eq!(q.ready, std::slice::from_ref(&give));
        q.confirm(&take.body);
        assert_eq!(q.ready, [give, take, end]);
        Ok(())
    }
}
